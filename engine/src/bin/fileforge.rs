//! `fileforge` — the FileForge command line. Same engine as the apps: every
//! conversion here is the exact code path the desktop and mobile apps run.
//!
//! Exit codes: 0 ok · 1 error · 2 usage · 3 not found · 4 unsupported ·
//! 5 partial (some files failed) · 6 offline/network · 7 not logged in /
//! session expired · 8 conflict or quota · 130 cancelled (Ctrl+C).

use clap::{Args, CommandFactory, Parser, Subcommand};
use fileforge_engine::{calls, cloud, jobs, ops};
use serde_json::{json, Value};
use std::io::{IsTerminal, Read, Write};
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::atomic::{AtomicU64, Ordering};

#[derive(Parser)]
#[command(name = "fileforge", version, about = "FileForge — convierte, comprime, analiza y sincroniza archivos", long_about = None, propagate_version = true)]
struct Cli {
    /// Salida JSON (para scripts)
    #[arg(long, global = true)]
    json: bool,
    /// Sin mensajes ni barras de progreso
    #[arg(short, long, global = true)]
    quiet: bool,
    /// Más detalle (rutas completas, hashes, tiempos)
    #[arg(short, long, global = true)]
    verbose: bool,
    /// Sin barra de progreso (sigue mostrando el resultado)
    #[arg(long, global = true)]
    no_progress: bool,
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Args, Clone, Default)]
struct Tuning {
    /// Calidad 1-100 (JPEG/WebP/AVIF) o compresión
    #[arg(long)]
    quality: Option<u64>,
    /// Ancho de salida en píxeles
    #[arg(long)]
    width: Option<u64>,
    /// Alto de salida en píxeles
    #[arg(long)]
    height: Option<u64>,
    /// Redimensionado: fit (encajar), exact (exacto), fill (recortar)
    #[arg(long)]
    mode: Option<String>,
    /// Bitrate de audio, p. ej. 192k
    #[arg(long)]
    bitrate: Option<String>,
    /// Frecuencia de muestreo (Hz), p. ej. 44100
    #[arg(long)]
    sample_rate: Option<u64>,
    /// Fotogramas por segundo (vídeo)
    #[arg(long)]
    fps: Option<f64>,
    /// Calidad de vídeo CRF (14-40, menor = mejor)
    #[arg(long)]
    crf: Option<u64>,
    /// Opción extra del motor: clave=valor (repetible)
    #[arg(long = "opt", value_name = "K=V")]
    opts: Vec<String>,
}

impl Tuning {
    fn apply(&self, o: &mut Value) {
        let mut set = |k: &str, v: Value| {
            if !v.is_null() {
                o[k] = v;
            }
        };
        set("quality", json!(self.quality));
        set("width", json!(self.width));
        set("height", json!(self.height));
        set("mode", json!(self.mode));
        set("audio_bitrate", json!(self.bitrate));
        set("sample_rate", json!(self.sample_rate));
        set("fps", json!(self.fps));
        set("crf", json!(self.crf));
        for kv in &self.opts {
            let (k, v) = kv.split_once('=').unwrap_or((kv, "true"));
            o[k] = serde_json::from_str(v).unwrap_or(Value::String(v.into()));
        }
    }
}

#[derive(Subcommand)]
enum Cmd {
    /// Comprueba el entorno: FFmpeg, LibreOffice, poppler, carpeta de datos y nube
    Doctor,
    /// Formatos y conversiones disponibles
    Formats,
    /// Metadatos de un archivo o carpeta (tamaño, fechas, EXIF, streams, páginas…)
    Info {
        path: PathBuf,
        /// Incluye MD5, SHA-1, SHA-256, BLAKE3 y CRC32
        #[arg(long)]
        hash: bool,
    },
    /// Detecta el formato real por su contenido (no por la extensión)
    Detect { paths: Vec<PathBuf> },
    /// Convierte archivos a otro formato
    Convert {
        #[arg(required = true)]
        inputs: Vec<PathBuf>,
        /// Formato de destino (webp, pdf, mp3, docx, zip…)
        #[arg(long, short = 't')]
        to: String,
        /// Carpeta de salida (por defecto, junto al original)
        #[arg(long, short = 'o')]
        out: Option<PathBuf>,
        #[command(flatten)]
        tune: Tuning,
    },
    /// Comprime imágenes o vídeos manteniendo el formato (o cambiándolo con --to)
    Compress {
        #[arg(required = true)]
        inputs: Vec<PathBuf>,
        #[arg(long, short = 't')]
        to: Option<String>,
        #[arg(long, short = 'o')]
        out: Option<PathBuf>,
        #[command(flatten)]
        tune: Tuning,
    },
    /// Redimensiona imágenes
    Resize {
        #[arg(required = true)]
        inputs: Vec<PathBuf>,
        #[arg(long, short = 't')]
        to: Option<String>,
        #[arg(long, short = 'o')]
        out: Option<PathBuf>,
        #[command(flatten)]
        tune: Tuning,
    },
    /// Convierte todos los archivos compatibles de una carpeta
    Batch {
        dir: PathBuf,
        #[arg(long, short = 't')]
        to: String,
        /// Incluye subcarpetas
        #[arg(long, short = 'r')]
        recursive: bool,
        /// Solo estas extensiones (png,jpg,…)
        #[arg(long, value_delimiter = ',')]
        only: Vec<String>,
        #[arg(long, short = 'o')]
        out: Option<PathBuf>,
        #[command(flatten)]
        tune: Tuning,
    },
    /// Crea un archivo comprimido (zip, 7z, tar, tar.gz, tar.bz2, tar.xz)
    Archive {
        #[arg(required = true)]
        inputs: Vec<PathBuf>,
        #[arg(long, short = 'f', default_value = "zip")]
        format: String,
        /// Archivo de salida
        #[arg(long, short = 'o')]
        out: Option<PathBuf>,
        /// Nivel de compresión 0-9
        #[arg(long)]
        level: Option<u64>,
    },
    /// Extrae archivos comprimidos (protegido contra path traversal)
    Extract {
        #[arg(required = true)]
        archives: Vec<PathBuf>,
        #[arg(long, short = 'o')]
        out: Option<PathBuf>,
    },
    /// Lista el contenido de un archivo comprimido
    List { archive: PathBuf },
    /// Verifica la integridad de archivos comprimidos
    Test {
        #[arg(required = true)]
        archives: Vec<PathBuf>,
    },
    /// Calcula hashes (md5, sha1, sha256, sha512, blake3, crc32)
    Hash {
        #[arg(required = true)]
        paths: Vec<PathBuf>,
        #[arg(long, short = 'a', value_delimiter = ',', default_value = "sha256")]
        algorithms: Vec<String>,
        /// Escribe un archivo SHA256SUMS
        #[arg(long)]
        write: bool,
    },
    /// Verifica un archivo de sumas (SHA256SUMS…) o un archivo con --expected
    Verify {
        path: PathBuf,
        #[arg(long)]
        expected: Option<String>,
        #[arg(long)]
        algorithm: Option<String>,
    },
    /// Elimina metadatos (EXIF, XMP, IPTC, texto) de imágenes
    Strip {
        #[arg(required = true)]
        inputs: Vec<PathBuf>,
        #[arg(long)]
        in_place: bool,
    },
    /// Genera un código QR (PNG o SVG)
    Qr {
        text: String,
        #[arg(long, short = 'o')]
        out: Option<PathBuf>,
        #[arg(long, default_value_t = 512)]
        size: u64,
    },
    /// Renombrado masivo (vista previa con --dry-run)
    Rename {
        #[arg(required = true)]
        files: Vec<PathBuf>,
        #[arg(long)]
        find: Option<String>,
        #[arg(long)]
        replace: Option<String>,
        #[arg(long)]
        regex: bool,
        /// lower | upper | title
        #[arg(long)]
        case: Option<String>,
        /// Plantilla: {name} {n} {date} {ext}
        #[arg(long)]
        template: Option<String>,
        #[arg(long, default_value_t = 1)]
        start: u64,
        #[arg(long)]
        dry_run: bool,
    },
    /// Compara dos archivos o dos carpetas
    Compare { a: PathBuf, b: PathBuf },
    /// Analiza qué ocupa espacio en una carpeta
    Du { dir: PathBuf },
    /// Operaciones PDF
    Pdf {
        #[command(subcommand)]
        cmd: PdfCmd,
    },
    /// Historial de operaciones (compartido con la app)
    History {
        #[arg(long, default_value_t = 30)]
        limit: u64,
        #[arg(long)]
        clear: bool,
    },
    /// Borra los temporales de FileForge
    CleanTemp,
    /// Autocompletado para bash, zsh, fish, powershell o elvish
    Completions { shell: clap_complete::Shell },
    /// Inicia sesión en FileForge Cloud
    Login {
        #[arg(long)]
        email: Option<String>,
        /// Lee la contraseña de la entrada estándar
        #[arg(long)]
        password_stdin: bool,
        #[arg(long)]
        server: Option<String>,
    },
    /// Crea una cuenta en FileForge Cloud
    Register {
        #[arg(long)]
        email: Option<String>,
        #[arg(long)]
        name: Option<String>,
        #[arg(long)]
        password_stdin: bool,
        #[arg(long)]
        server: Option<String>,
    },
    /// Cierra la sesión de este dispositivo
    Logout,
    /// FileForge Cloud: archivos, sincronización, compartición
    Cloud {
        #[command(subcommand)]
        cmd: CloudCmd,
    },
}

#[derive(Subcommand)]
enum PdfCmd {
    /// Une varios PDF
    Merge {
        #[arg(required = true)]
        inputs: Vec<PathBuf>,
        #[arg(long, short = 'o')]
        out: Option<PathBuf>,
    },
    /// Separa un PDF en páginas
    Split {
        input: PathBuf,
        #[arg(long, short = 'o')]
        out: Option<PathBuf>,
    },
    /// Crea un PDF a partir de imágenes
    FromImages {
        #[arg(required = true)]
        inputs: Vec<PathBuf>,
        #[arg(long, short = 'o')]
        out: Option<PathBuf>,
    },
}

#[derive(Subcommand)]
enum CloudCmd {
    /// Estado: servidor, cuenta, espacio y sincronización
    Status,
    /// Cambia el servidor (p. ej. uno propio)
    Server { url: String },
    /// Lista una carpeta de la nube
    Ls {
        #[arg(default_value = "/")]
        path: String,
    },
    /// Sube archivos o carpetas
    Upload {
        #[arg(required = true)]
        files: Vec<PathBuf>,
        /// Carpeta remota de destino
        #[arg(long, default_value = "/")]
        to: String,
        /// Si ya existe: rename | version | error
        #[arg(long, default_value = "rename")]
        on_conflict: String,
    },
    /// Descarga archivos o carpetas
    Download {
        #[arg(required = true)]
        paths: Vec<String>,
        #[arg(long, short = 'o')]
        out: Option<PathBuf>,
    },
    /// Crea una carpeta (con padres)
    Mkdir { path: String },
    /// Mueve a la papelera de la nube
    Rm {
        #[arg(required = true)]
        paths: Vec<String>,
    },
    /// Mueve o renombra
    Mv { from: String, to: String },
    /// Copia
    Cp { from: String, to: String },
    /// Busca por nombre
    Search { query: String },
    /// Espacio usado
    Quota,
    /// Crea un enlace para compartir
    Share {
        path: String,
        #[arg(long)]
        password: Option<String>,
        /// Caduca en N horas
        #[arg(long)]
        expires: Option<u64>,
        #[arg(long)]
        max_downloads: Option<u64>,
    },
    /// Enlaces compartidos
    Shares,
    /// Revoca un enlace
    Unshare { id: String },
    /// Historial de subidas y descargas
    Transfers {
        #[arg(long, default_value_t = 30)]
        limit: u64,
    },
    /// Papelera de la nube: list | restore ID | purge ID | empty
    Trash {
        #[arg(default_value = "list")]
        action: String,
        id: Option<String>,
    },
    /// Versiones de un archivo (y restaurar con --restore ID)
    Versions {
        path: String,
        #[arg(long)]
        restore: Option<String>,
    },
    /// Sincroniza carpetas (sin opciones: todas)
    Sync {
        /// Añade una carpeta local a sincronizar
        #[arg(long)]
        add: Option<PathBuf>,
        /// Carpeta remota para --add
        #[arg(long)]
        remote: Option<String>,
        /// two_way | upload | download
        #[arg(long, default_value = "two_way")]
        mode: String,
        #[arg(long)]
        list: bool,
        #[arg(long)]
        remove: Option<String>,
        /// Solo esta pareja
        #[arg(long)]
        pair: Option<String>,
        /// Repite cada N segundos (sincronización automática)
        #[arg(long)]
        watch: Option<u64>,
        /// Últimas acciones de sincronización
        #[arg(long)]
        log: bool,
    },
    /// Convierte un archivo de la nube en este dispositivo
    Convert {
        path: String,
        #[arg(long, short = 't')]
        to: String,
        /// cloud | local | both
        #[arg(long, default_value = "cloud")]
        save: String,
        #[arg(long, short = 'o')]
        out: Option<PathBuf>,
    },
    /// Sesiones y dispositivos con acceso a la cuenta
    Sessions,
    /// Revoca una sesión (cierra la sesión en ese dispositivo)
    Revoke { id: String },
    /// Actividad reciente de la cuenta
    Activity,
    /// Elimina la cuenta y todos sus archivos (pide la contraseña)
    DeleteAccount {
        #[arg(long)]
        password_stdin: bool,
        /// No preguntar confirmación
        #[arg(long)]
        yes: bool,
    },
}

struct Out {
    json: bool,
    quiet: bool,
    verbose: bool,
    progress: bool,
}

static CURRENT_JOB: AtomicU64 = AtomicU64::new(0);

fn code_for(err: &str) -> u8 {
    if err.starts_with("[auth]") {
        7
    } else if err.starts_with("[offline]") || err.starts_with("[ratelimit]") {
        6
    } else if err.starts_with("[conflict]") || err.starts_with("[quota]") {
        8
    } else if err.starts_with("[notfound]") || err.starts_with("No existe") {
        3
    } else if err.contains("No hay conversión") || err.contains("no soportado") || err.contains("necesita LibreOffice") {
        4
    } else if err.contains("cancelado") {
        130
    } else {
        1
    }
}

fn clean(err: &str) -> String {
    match err.strip_prefix('[').and_then(|r| r.split_once("] ")) {
        Some((_, rest)) => rest.to_string(),
        None => err.to_string(),
    }
}

fn human(b: u64) -> String {
    ops::tools::human(b)
}

impl Out {
    fn print(&self, v: &Value, text: impl FnOnce() -> String) {
        if self.json {
            println!("{}", serde_json::to_string_pretty(v).unwrap());
        } else if !self.quiet {
            let t = text();
            if !t.is_empty() {
                println!("{t}");
            }
        }
    }

    /// Submit a job and wait, with a progress bar and Ctrl+C cancellation.
    fn run(&self, op: &str, inputs: Vec<PathBuf>, output_dir: Option<PathBuf>, output: Option<PathBuf>, options: Value) -> Result<jobs::Status, (u8, String)> {
        let req = ops::Request { op: op.into(), inputs, output_dir, output, options };
        let id = jobs::submit(req).map_err(|e| (code_for(&e), e))?;
        CURRENT_JOB.store(id, Ordering::SeqCst);
        let bar = if self.progress && !self.quiet && !self.json && std::io::stderr().is_terminal() {
            let b = indicatif::ProgressBar::new(1000);
            b.set_style(indicatif::ProgressStyle::with_template("{spinner:.magenta} [{bar:32.magenta/blue}] {percent:>3}% {msg}").unwrap().progress_chars("━╸─"));
            Some(b)
        } else {
            None
        };
        let st = jobs::wait(id, |s| {
            if let Some(b) = &bar {
                b.set_position((s.progress * 1000.0) as u64);
                let mut m = s.message.clone();
                if s.bytes_total > 0 {
                    m = format!("{} / {} · {}/s  {}", human(s.bytes_done), human(s.bytes_total), human(s.rate as u64), s.current.as_deref().map(|c| c.rsplit(['/', '\\']).next().unwrap_or(c)).unwrap_or(""));
                }
                b.set_message(m.chars().take(70).collect::<String>());
                b.tick();
            }
        })
        .ok_or((1, "El trabajo desapareció".to_string()))?;
        if let Some(b) = bar {
            b.finish_and_clear();
        }
        CURRENT_JOB.store(0, Ordering::SeqCst);
        Ok(st)
    }

    fn report(&self, st: &jobs::Status) -> Result<(), (u8, String)> {
        let v = serde_json::to_value(st).unwrap();
        self.print(&v, || {
            let mut s = String::new();
            for o in &st.outputs {
                let size = if o.bytes > 0 { format!(" ({})", human(o.bytes)) } else { String::new() };
                let check = if o.verified { "✔" } else { "•" };
                s += &format!("{check} {}{size}\n", o.path);
                if self.verbose && !o.sha256.is_empty() {
                    s += &format!("    sha256 {}\n", o.sha256);
                }
            }
            for e in &st.errors {
                s += &format!("✘ {}: {}\n", e.input, clean(&e.error));
            }
            if self.verbose {
                if let (Some(a), Some(b)) = (st.started_ms, st.finished_ms) {
                    s += &format!("  {:.2} s · {}\n", (b - a) as f64 / 1000.0, st.message);
                }
            }
            s.trim_end().to_string()
        });
        match st.state {
            jobs::State::Done => Ok(()),
            jobs::State::Partial => Err((5, format!("{} archivo(s) fallaron", st.errors.len()))),
            jobs::State::Cancelled => Err((130, "Cancelado".into())),
            _ => {
                let msg = st.errors.first().map(|e| e.error.clone()).unwrap_or_else(|| st.message.clone());
                Err((code_for(&msg), msg))
            }
        }
    }
}

fn kv_table(rows: &[(&str, String)]) -> String {
    let w = rows.iter().map(|r| r.0.chars().count()).max().unwrap_or(0);
    rows.iter().filter(|r| !r.1.is_empty()).map(|(k, v)| format!("{k:<w$}  {v}")).collect::<Vec<_>>().join("\n")
}

fn call(method: &str, args: Value) -> Result<Value, (u8, String)> {
    calls::call(method, &args).map_err(|e| (code_for(&e), e))
}

fn api(method: &str, path: &str, body: Option<Value>) -> Result<Value, (u8, String)> {
    let mut a = json!({ "method": method, "path": path });
    if let Some(b) = body {
        a["body"] = b;
    }
    call("cloud.api", a)
}

fn node_of(path: &str) -> Result<Option<Value>, (u8, String)> {
    Ok(call("cloud.resolve", json!({ "path": path }))?["node"].clone()).map(|v: Value| if v.is_null() { None } else { Some(v) })
}

fn read_password(prompt: &str, stdin: bool) -> Result<String, (u8, String)> {
    if stdin {
        let mut s = String::new();
        std::io::stdin().read_to_string(&mut s).map_err(|e| (1, e.to_string()))?;
        return Ok(s.trim_end_matches(['\n', '\r']).to_string());
    }
    rpassword::prompt_password(prompt).map_err(|e| (1, e.to_string()))
}

fn ask(prompt: &str) -> String {
    eprint!("{prompt}");
    let _ = std::io::stderr().flush();
    let mut s = String::new();
    let _ = std::io::stdin().read_line(&mut s);
    s.trim().to_string()
}

fn when(ms: Option<u64>) -> String {
    ms.and_then(|m| chrono::DateTime::from_timestamp_millis(m as i64)).map(|d| d.with_timezone(&chrono::Local).format("%Y-%m-%d %H:%M").to_string()).unwrap_or_default()
}

fn list_nodes(items: &[Value]) -> String {
    let mut s = String::new();
    for n in items {
        let dir = n["is_dir"].as_bool() == Some(true);
        let size = if dir { "—".to_string() } else { human(n["size"].as_u64().unwrap_or(0)) };
        let fav = if n["favorite"].as_bool() == Some(true) { "★" } else { " " };
        s += &format!("{fav} {:>10}  {:16}  {}{}\n", size, n["updated_at"].as_str().unwrap_or("").get(..16).unwrap_or("").replace('T', " "), n["name"].as_str().unwrap_or(""), if dir { "/" } else { "" });
    }
    s.trim_end().to_string()
}

fn run(cli: Cli) -> Result<(), (u8, String)> {
    let out = Out { json: cli.json, quiet: cli.quiet, verbose: cli.verbose, progress: !cli.no_progress };
    match cli.cmd {
        Cmd::Doctor => {
            let d = call("doctor", json!({}))?;
            out.print(&d, || {
                let t = |k: &str| {
                    let x = &d[k];
                    if x["found"].as_bool() == Some(true) { format!("✔ {}", x["version"].as_str().unwrap_or("")) } else { "✘ no encontrado".into() }
                };
                kv_table(&[
                    ("FileForge", format!("{} ({}/{}, {} CPU)", d["version"].as_str().unwrap_or(""), d["os"].as_str().unwrap_or(""), d["arch"].as_str().unwrap_or(""), d["cpus"])),
                    ("Datos", format!("{} {}", d["data_dir"].as_str().unwrap_or(""), if d["data_dir_writable"].as_bool() == Some(true) { "✔" } else { "✘ sin escritura" })),
                    ("FFmpeg", t("ffmpeg")),
                    ("ffprobe", t("ffprobe")),
                    ("LibreOffice", t("libreoffice") + if d["libreoffice"]["found"].as_bool() != Some(true) { " (opcional: alta fidelidad DOCX/PPTX → PDF)" } else { "" }),
                    ("pdftoppm", t("pdftoppm")),
                    ("Nube", format!("{} · {}", d["cloud"]["server"].as_str().unwrap_or(""), if d["cloud"]["logged_in"].as_bool() == Some(true) { format!("sesión de {}", d["cloud"]["user"]["email"].as_str().unwrap_or("")) } else { "sin sesión".into() })),
                ])
            });
        }
        Cmd::Formats => {
            let f = call("formats", json!({}))?;
            out.print(&f, || {
                let row = |k: &str, label: &str| {
                    let x = &f[k];
                    let list = |v: &Value| v.as_array().map(|a| a.iter().filter_map(|s| s.as_str()).collect::<Vec<_>>().join(" ")).unwrap_or_default();
                    format!("{label}\n  entrada: {}\n  salida:  {}\n  motor:   {}{}\n", list(&x["in"]), list(&x["out"]), x["backend"].as_str().unwrap_or(""), if x["available"].as_bool() == Some(false) { "  (no disponible: falta la herramienta)" } else { "" })
                };
                let mut s = row("image", "Imágenes") + &row("audio", "Audio") + &row("video", "Vídeo") + &row("document", "Documentos");
                s += &format!("Archivos comprimidos\n  crear:   {}\n  extraer: {}\n", f["archive"]["create"].as_array().map(|a| a.iter().filter_map(|x| x.as_str()).collect::<Vec<_>>().join(" ")).unwrap_or_default(), f["archive"]["extract"].as_array().map(|a| a.iter().filter_map(|x| x.as_str()).collect::<Vec<_>>().join(" ")).unwrap_or_default());
                s += "PDF\n  unir · separar · imágenes → PDF · PDF → TXT/MD/HTML/DOCX · PDF → PNG/JPG";
                s
            });
        }
        Cmd::Info { path, hash } => {
            let i = call("info", json!({ "path": path, "hashes": hash }))?;
            out.print(&i, || {
                let d = &i["detect"];
                let mut rows = vec![
                    ("Nombre", i["name"].as_str().unwrap_or("").to_string()),
                    ("Tipo", format!("{} · {}{}", d["description"].as_str().unwrap_or(""), d["mime"].as_str().unwrap_or(""), if d["mismatch"].as_bool() == Some(true) { "  ⚠ la extensión no coincide con el contenido" } else { "" })),
                    ("Tamaño", format!("{} ({} bytes)", human(i["size"].as_u64().unwrap_or(0)), i["size"])),
                    ("Modificado", when(i["modified_ms"].as_u64())),
                    ("Creado", when(i["created_ms"].as_u64())),
                    ("Permisos", i["mode"].as_str().unwrap_or("").to_string()),
                ];
                if let Some(im) = i.get("image") {
                    rows.push(("Imagen", format!("{} × {} px · {}", im["width"], im["height"], im["format"].as_str().unwrap_or(""))));
                }
                if let Some(m) = i.get("media") {
                    rows.push(("Duración", m["duration"].as_f64().map(|d| format!("{:.0}:{:02.0}", (d / 60.0).floor(), d % 60.0)).unwrap_or_default()));
                    rows.push(("Contenedor", m["format"].as_str().unwrap_or("").to_string()));
                    for s in m["streams"].as_array().into_iter().flatten() {
                        rows.push(("Stream", format!("{} {} {}", s["type"].as_str().unwrap_or(""), s["codec"].as_str().unwrap_or(""), if s["type"] == "video" { format!("{}×{} {} fps", s["width"], s["height"], s["fps"]) } else { format!("{} Hz {} canales", s["sample_rate"].as_str().unwrap_or(""), s["channels"]) })));
                    }
                }
                if let Some(p) = i.get("pdf") {
                    rows.push(("PDF", format!("{} páginas · versión {} {}", p["pages"], p["version"].as_str().unwrap_or(""), p["title"].as_str().map(|t| format!("· «{t}»")).unwrap_or_default())));
                }
                if let Some(a) = i.get("archive") {
                    rows.push(("Contenido", format!("{} entradas · {} sin comprimir", a["entries"], human(a["uncompressed"].as_u64().unwrap_or(0)))));
                }
                if let Some(t) = i.get("text") {
                    rows.push(("Texto", format!("{} líneas · {} palabras · {}", t["lines"], t["words"], t["line_endings"].as_str().unwrap_or(""))));
                }
                if let Some(f) = i.get("folder") {
                    rows.push(("Carpeta", format!("{} archivos · {} carpetas · {}", f["files"], f["folders"], human(f["bytes"].as_u64().unwrap_or(0)))));
                }
                let mut s = kv_table(&rows);
                if let Some(ex) = i["exif"].as_array().filter(|a| !a.is_empty()) {
                    s += &format!("\nEXIF ({} campos)", ex.len());
                    for e in ex.iter().take(if out.verbose { 200 } else { 12 }) {
                        s += &format!("\n  {:<24} {}", e["tag"].as_str().unwrap_or(""), e["value"].as_str().unwrap_or(""));
                    }
                }
                if let Some(h) = i["hashes"].as_object() {
                    for (k, v) in h {
                        s += &format!("\n{k:<10} {}", v.as_str().unwrap_or(""));
                    }
                }
                s
            });
        }
        Cmd::Detect { paths } => {
            let mut all = vec![];
            for p in &paths {
                let d = call("detect", json!({ "path": p }))?;
                all.push(json!({ "path": p, "detect": d }));
            }
            let v = json!(all);
            out.print(&v, || {
                all.iter()
                    .map(|x| {
                        let d = &x["detect"];
                        format!("{}: {} ({}, .{}, por {}){}", x["path"].as_str().unwrap_or(""), d["description"].as_str().unwrap_or(""), d["mime"].as_str().unwrap_or(""), d["ext"].as_str().unwrap_or(""), d["by"].as_str().unwrap_or(""), if d["mismatch"].as_bool() == Some(true) { " ⚠ extensión engañosa" } else { "" })
                    })
                    .collect::<Vec<_>>()
                    .join("\n")
            });
        }
        Cmd::Convert { inputs, to, out: dir, tune } => convert_many(&out, inputs, &to, dir, &tune)?,
        Cmd::Batch { dir, to, recursive, only, out: odir, tune } => {
            let mut files = vec![];
            let mut stack = vec![dir.clone()];
            while let Some(d) = stack.pop() {
                for e in std::fs::read_dir(&d).map_err(|e| (3, format!("{}: {e}", d.display())))?.flatten() {
                    let p = e.path();
                    if p.is_dir() {
                        if recursive {
                            stack.push(p);
                        }
                    } else if (only.is_empty() || only.iter().any(|x| x.eq_ignore_ascii_case(&ops::ext_of(&p)))) && ops::route(&p, &to).is_ok() && ops::ext_of(&p) != to {
                        files.push(p);
                    }
                }
            }
            files.sort();
            if files.is_empty() {
                return Err((4, format!("No hay archivos convertibles a .{to} en {}", dir.display())));
            }
            if !out.quiet && !out.json {
                eprintln!("{} archivo(s) → .{to}", files.len());
            }
            convert_many(&out, files, &to, odir, &tune)?;
        }
        Cmd::Compress { inputs, to, out: dir, mut tune } => {
            tune.quality = tune.quality.or(Some(75));
            for i in &inputs {
                let t = to.clone().unwrap_or_else(|| ops::ext_of(i));
                let t = if ops::VIDEO_EXT.contains(&t.as_str()) {
                    tune.crf = tune.crf.or(Some(28));
                    t
                } else {
                    t
                };
                let (op, mut o) = ops::route(i, if t == ops::ext_of(i) && ops::IMAGE_IN.contains(&t.as_str()) { &t } else { &t }).map_err(|e| (4, e))?;
                if op == "image.convert" {
                    o["optimize"] = json!(true);
                }
                tune.apply(&mut o);
                let st = out.run(&op, vec![i.clone()], dir.clone(), None, o)?;
                out.report(&st)?;
                if !out.json && !out.quiet {
                    if let Some(o) = st.outputs.first() {
                        let before = i.metadata().map(|m| m.len()).unwrap_or(0);
                        println!("  {} → {} ({:+.1} %)", human(before), human(o.bytes), (o.bytes as f64 / before.max(1) as f64 - 1.0) * 100.0);
                    }
                }
            }
        }
        Cmd::Resize { inputs, to, out: dir, tune } => {
            if tune.width.is_none() && tune.height.is_none() {
                return Err((2, "Indica --width y/o --height".into()));
            }
            for i in &inputs {
                let t = to.clone().unwrap_or_else(|| ops::ext_of(i));
                let mut o = json!({ "format": if t == "jpg" { "jpeg".to_string() } else { t } });
                tune.apply(&mut o);
                let st = out.run("image.convert", vec![i.clone()], dir.clone(), None, o)?;
                out.report(&st)?;
            }
        }
        Cmd::Archive { inputs, format, out: file, level } => {
            let st = out.run("archive.create", inputs, None, file, json!({ "format": format, "level": level }))?;
            out.report(&st)?;
        }
        Cmd::Extract { archives, out: dir } => {
            let st = out.run("archive.extract", archives, dir, None, json!({}))?;
            out.report(&st)?;
        }
        Cmd::List { archive } => {
            let l = call("archive.list", json!({ "path": archive }))?;
            out.print(&l, || {
                let mut s = String::new();
                for e in l["entries"].as_array().into_iter().flatten() {
                    s += &format!("{:>10}  {}{}\n", if e["is_dir"].as_bool() == Some(true) { "—".into() } else { human(e["size"].as_u64().unwrap_or(0)) }, e["name"].as_str().unwrap_or(""), if e["safe"].as_bool() == Some(false) { "  ⚠ ruta insegura (se omitirá al extraer)" } else { "" });
                }
                s + &format!("{} · {} entradas · {} sin comprimir ({} comprimido)", l["format"].as_str().unwrap_or("").to_uppercase(), l["count"], human(l["total_size"].as_u64().unwrap_or(0)), human(l["archive_size"].as_u64().unwrap_or(0)))
            });
        }
        Cmd::Test { archives } => {
            let st = out.run("archive.test", archives, None, None, json!({}))?;
            out.print(&st.result, || {
                st.result.as_array().into_iter().flatten().map(|r| format!("{} {}  ({} entradas, {})", if r["result"]["ok"].as_bool() == Some(true) { "✔ íntegro" } else { "✘ dañado" }, r["path"].as_str().unwrap_or(""), r["result"]["entries"], r["result"]["error"].as_str().filter(|e| !e.is_empty()).unwrap_or("CRC correctos"))).collect::<Vec<_>>().join("\n")
            });
            if st.state != jobs::State::Done {
                return Err((5, "Hay archivos dañados".into()));
            }
        }
        Cmd::Hash { paths, algorithms, write } => {
            let st = out.run("tools.hash", paths, None, None, json!({ "algorithms": algorithms, "write_sums": write }))?;
            out.print(&st.result, || {
                let mut s = String::new();
                for f in st.result["files"].as_array().into_iter().flatten() {
                    for a in &algorithms {
                        s += &format!("{}  {}{}\n", f["hashes"][a.as_str()].as_str().unwrap_or(""), f["path"].as_str().unwrap_or(""), if algorithms.len() > 1 { format!("  ({a})") } else { String::new() });
                    }
                }
                for o in &st.outputs {
                    s += &format!("✔ escrito {}\n", o.path);
                }
                s.trim_end().to_string()
            });
            if st.state != jobs::State::Done {
                return out.report(&st);
            }
        }
        Cmd::Verify { path, expected, algorithm } => {
            let st = out.run("tools.verify", vec![path], None, None, json!({ "expected": expected, "algorithm": algorithm }))?;
            out.print(&st.result, || {
                st.result["checks"].as_array().into_iter().flatten().map(|c| format!("{} {}", match c["status"].as_str() { Some("ok") => "✔ OK     ", Some("mismatch") => "✘ ERROR  ", _ => "✘ FALTA  " }, c["path"].as_str().unwrap_or(""))).collect::<Vec<_>>().join("\n")
            });
            if st.result["failed"].as_u64().unwrap_or(1) > 0 {
                return Err((5, "La verificación falló".into()));
            }
        }
        Cmd::Strip { inputs, in_place } => {
            let st = out.run("meta.strip", inputs, None, None, json!({ "in_place": in_place }))?;
            out.report(&st)?;
        }
        Cmd::Qr { text, out: file, size } => {
            let file = file.unwrap_or_else(|| PathBuf::from("qr.png"));
            let r = call("qr", json!({ "text": text, "size": size, "save": file }))?;
            let v = json!({ "saved": r["saved"], "modules": r["modules"], "pixels": r["pixels"] });
            out.print(&v, || format!("✔ {} ({} módulos, {} px)", r["saved"].as_str().unwrap_or(""), r["modules"], r["pixels"]));
        }
        Cmd::Rename { files, find, replace, regex, case, template, start, dry_run } => {
            let args = json!({ "paths": files, "find": find, "replace": replace, "regex": regex, "case": case, "template": template, "start": start });
            let r = if dry_run { call("rename.preview", args)? } else { call("rename.apply", args)? };
            out.print(&r, || {
                let plan = r["plan"].as_array().cloned().unwrap_or_default();
                let mut s: String = plan.iter().filter(|p| p["changed"].as_bool() == Some(true)).map(|p| format!("{} → {}{}\n", p["from"].as_str().unwrap_or("").rsplit(['/', '\\']).next().unwrap_or(""), p["name"].as_str().unwrap_or(""), if p["conflict"].as_bool() == Some(true) { "  ⚠ conflicto" } else { "" })).collect();
                s += &if dry_run { "(vista previa: no se ha cambiado nada)".to_string() } else { format!("✔ {} archivo(s) renombrados", r["renamed"]) };
                s
            });
        }
        Cmd::Compare { a, b } => {
            let r = call("compare", json!({ "a": a, "b": b }))?;
            out.print(&r, || {
                if r["kind"] == "folders" {
                    let l = |k: &str| r[k].as_array().map(|a| a.iter().filter_map(|x| x.as_str()).map(|x| format!("  {x}")).collect::<Vec<_>>().join("\n")).unwrap_or_default();
                    format!("{}\nIguales: {}\nSolo en A:\n{}\nSolo en B:\n{}\nDistintos:\n{}", if r["identical"].as_bool() == Some(true) { "✔ Carpetas idénticas" } else { "≠ Las carpetas difieren" }, r["same"], l("only_a"), l("only_b"), l("different"))
                } else if r["identical"].as_bool() == Some(true) {
                    format!("✔ Archivos idénticos (SHA-256 {})", r["sha256_a"].as_str().unwrap_or(""))
                } else {
                    format!("≠ Distintos: {} vs {}{}\n{}", human(r["size_a"].as_u64().unwrap_or(0)), human(r["size_b"].as_u64().unwrap_or(0)), r["similarity"].as_f64().map(|s| format!(" · {s} % similares")).unwrap_or_default(), r["diff"].as_str().unwrap_or(""))
                }
            });
        }
        Cmd::Du { dir } => {
            let st = out.run("tools.du", vec![dir], None, None, json!({}))?;
            let r = st.result.clone();
            out.print(&r, || {
                let mut s = format!("{} en {} archivos y {} carpetas\n\nPor carpeta/archivo:\n", human(r["bytes"].as_u64().unwrap_or(0)), r["files"], r["folders"]);
                for c in r["children"].as_array().into_iter().flatten().take(15) {
                    s += &format!("  {:>10}  {}\n", human(c["bytes"].as_u64().unwrap_or(0)), c["name"].as_str().unwrap_or(""));
                }
                s += "\nPor tipo:\n";
                for c in r["by_extension"].as_array().into_iter().flatten().take(10) {
                    s += &format!("  {:>10}  .{} ({} archivos)\n", human(c["bytes"].as_u64().unwrap_or(0)), c["ext"].as_str().unwrap_or(""), c["count"]);
                }
                s.trim_end().to_string()
            });
        }
        Cmd::Pdf { cmd } => {
            let st = match cmd {
                PdfCmd::Merge { inputs, out: o } => out.run("pdf.merge", inputs, None, o, json!({}))?,
                PdfCmd::Split { input, out: o } => out.run("pdf.split", vec![input], o, None, json!({}))?,
                PdfCmd::FromImages { inputs, out: o } => out.run("pdf.from_images", inputs, None, o, json!({}))?,
            };
            out.report(&st)?;
        }
        Cmd::History { limit, clear } => {
            if clear {
                let r = call("history.clear", json!({}))?;
                out.print(&r, || "✔ Historial borrado".into());
                return Ok(());
            }
            let r = call("history.list", json!({ "limit": limit }))?;
            out.print(&r, || {
                r["items"].as_array().into_iter().flatten().map(|h| format!("{}  {:<10} {:<16} {}", when(h["finished_ms"].as_u64()), h["state"].as_str().unwrap_or(""), h["op"].as_str().unwrap_or(""), h["message"].as_str().unwrap_or(""))).collect::<Vec<_>>().join("\n")
            });
        }
        Cmd::CleanTemp => {
            let r = call("clean_temp", json!({}))?;
            out.print(&r, || format!("✔ {} elemento(s) eliminados, {} liberados ({})", r["removed"], human(r["bytes"].as_u64().unwrap_or(0)), r["dir"].as_str().unwrap_or("")));
        }
        Cmd::Completions { shell } => {
            clap_complete::generate(shell, &mut Cli::command(), "fileforge", &mut std::io::stdout());
        }
        Cmd::Login { email, password_stdin, server } => {
            let email = email.unwrap_or_else(|| ask("Correo: "));
            let password = read_password("Contraseña: ", password_stdin)?;
            let r = call("cloud.login", json!({ "email": email, "password": password, "server": server }))?;
            out.print(&r, || format!("✔ Sesión iniciada como {} en {} (dispositivo «{}»)", r["user"]["email"].as_str().unwrap_or(""), r["server"].as_str().unwrap_or(""), r["device_name"].as_str().unwrap_or("")));
        }
        Cmd::Register { email, name, password_stdin, server } => {
            let email = email.unwrap_or_else(|| ask("Correo: "));
            let name = name.unwrap_or_else(|| ask("Nombre: "));
            let password = read_password("Contraseña (mín. 10 caracteres): ", password_stdin)?;
            if !password_stdin {
                let again = read_password("Repite la contraseña: ", false)?;
                if again != password {
                    return Err((2, "Las contraseñas no coinciden".into()));
                }
            }
            let r = call("cloud.register", json!({ "email": email, "password": password, "display_name": name, "server": server }))?;
            out.print(&r, || {
                let codes = r["recovery_codes"].as_array().map(|a| a.iter().filter_map(|c| c.as_str()).collect::<Vec<_>>().join("  ")).unwrap_or_default();
                format!("✔ Cuenta creada para {}\n\nCódigos de recuperación (guárdalos: solo se muestran ahora):\n  {codes}", r["user"]["email"].as_str().unwrap_or(""))
            });
        }
        Cmd::Logout => {
            let r = call("cloud.logout", json!({}))?;
            out.print(&r, || "✔ Sesión cerrada en este dispositivo".into());
        }
        Cmd::Cloud { cmd } => cloud_cmd(&out, cmd)?,
    }
    Ok(())
}

fn convert_many(out: &Out, inputs: Vec<PathBuf>, to: &str, dir: Option<PathBuf>, tune: &Tuning) -> Result<(), (u8, String)> {
    // Group inputs by the op that handles them so each group is one job.
    let mut groups: Vec<(String, Value, Vec<PathBuf>)> = vec![];
    for i in inputs {
        if !i.exists() {
            return Err((3, format!("No existe: {}", i.display())));
        }
        let (op, mut o) = ops::route(&i, to).map_err(|e| (4, e))?;
        tune.apply(&mut o);
        match groups.iter_mut().find(|g| g.0 == op && g.1 == o) {
            Some(g) => g.2.push(i),
            None => groups.push((op, o, vec![i])),
        }
    }
    let mut worst: Option<(u8, String)> = None;
    for (op, o, files) in groups {
        let (single_out, out_dir) = if op == "pdf.from_images" || op == "archive.create" { (dir.clone().filter(|d| d.extension().is_some()), dir.clone().filter(|d| d.extension().is_none())) } else { (None, dir.clone()) };
        let st = out.run(&op, files, out_dir, single_out, o)?;
        if let Err(e) = out.report(&st) {
            worst = Some(e);
        }
    }
    match worst {
        Some(e) => Err(e),
        None => Ok(()),
    }
}

fn cloud_cmd(out: &Out, cmd: CloudCmd) -> Result<(), (u8, String)> {
    match cmd {
        CloudCmd::Status => {
            let s = call("cloud.session", json!({}))?;
            let health = call("cloud.health", json!({}));
            let quota = if s["logged_in"].as_bool() == Some(true) { api("GET", "/quota", None).ok() } else { None };
            let pairs = call("cloud.sync.pairs", json!({}))?;
            let v = json!({ "session": s, "health": health.as_ref().ok(), "quota": quota, "sync": pairs["pairs"] });
            out.print(&v, || {
                let mut rows = vec![
                    ("Servidor", format!("{} {}", s["server"].as_str().unwrap_or(""), match &health { Ok(h) => format!("✔ en línea ({} ms, v{})", h["latency_ms"], h["version"].as_str().unwrap_or("")), Err(e) => format!("✘ {}", clean(&e.1)) })),
                    ("Cuenta", if s["logged_in"].as_bool() == Some(true) { format!("{} ({})", s["user"]["email"].as_str().unwrap_or(""), s["user"]["display_name"].as_str().unwrap_or("")) } else { "sin sesión — fileforge login".into() }),
                    ("Dispositivo", s["device_name"].as_str().unwrap_or("").to_string()),
                ];
                if let Some(q) = &quota {
                    rows.push(("Espacio", format!("{} de {} ({} archivos)", human(q["used_bytes"].as_u64().unwrap_or(0)), human(q["quota_bytes"].as_u64().unwrap_or(0)), q["files"])));
                }
                for p in pairs["pairs"].as_array().into_iter().flatten() {
                    rows.push(("Sincronización", format!("{} ↔ /{} · {} · {}", p["local"].as_str().unwrap_or(""), p["remote_name"].as_str().unwrap_or(""), p["last_status"].as_str().unwrap_or(""), when(p["last_sync_ms"].as_u64()))));
                }
                kv_table(&rows)
            });
        }
        CloudCmd::Server { url } => {
            let r = call("cloud.set_server", json!({ "server": url }))?;
            out.print(&r, || format!("✔ Servidor: {}", r["server"].as_str().unwrap_or("")));
        }
        CloudCmd::Ls { path } => {
            let parent = node_of(&path)?;
            let q = parent.as_ref().map(|n| n["id"].as_str().unwrap_or("").to_string()).unwrap_or_else(|| "root".into());
            if parent.as_ref().map(|n| n["is_dir"].as_bool() != Some(true)).unwrap_or(false) {
                let n = parent.unwrap();
                out.print(&n, || list_nodes(std::slice::from_ref(&n)));
                return Ok(());
            }
            let r = api("GET", &format!("/nodes?parent={q}"), None)?;
            out.print(&r, || {
                let items = r["items"].as_array().cloned().unwrap_or_default();
                if items.is_empty() { "(carpeta vacía)".into() } else { list_nodes(&items) }
            });
        }
        CloudCmd::Upload { files, to, on_conflict } => {
            let st = out.run("cloud.upload", files, None, None, json!({ "remote_path": to, "on_conflict": on_conflict }))?;
            out.report(&st)?;
        }
        CloudCmd::Download { paths, out: dir } => {
            let dir = dir.or_else(|| std::env::current_dir().ok());
            let st = out.run("cloud.download", vec![], dir, None, json!({ "remote_paths": paths }))?;
            out.report(&st)?;
        }
        CloudCmd::Mkdir { path } => {
            let mut parent: Option<String> = None;
            let mut last = Value::Null;
            for seg in path.split('/').filter(|s| !s.is_empty()) {
                let r = api("POST", "/folders", Some(json!({ "parent_id": parent, "name": seg })));
                last = match r {
                    Ok(n) => n,
                    Err((8, _)) => {
                        let sofar = path.split(seg).next().unwrap_or("").to_string() + seg;
                        node_of(&sofar)?.ok_or((3, "No se pudo crear".to_string()))?
                    }
                    Err(e) => return Err(e),
                };
                parent = last["id"].as_str().map(str::to_string);
            }
            out.print(&last, || format!("✔ /{}", path.trim_start_matches('/')));
        }
        CloudCmd::Rm { paths } => {
            for p in paths {
                let n = node_of(&p)?.ok_or((2, "No se puede borrar la raíz".to_string()))?;
                let r = api("DELETE", &format!("/nodes/{}", n["id"].as_str().unwrap_or("")), None)?;
                out.print(&r, || format!("✔ {p} → papelera (restaurable con `fileforge cloud trash restore`)"));
            }
        }
        CloudCmd::Mv { from, to } => {
            let n = node_of(&from)?.ok_or((2, "Ruta no válida".to_string()))?;
            let id = n["id"].as_str().unwrap_or("").to_string();
            // Destination: existing folder → move into it; otherwise rename (and move to its parent).
            let r = match node_of(&to) {
                Ok(Some(d)) if d["is_dir"].as_bool() == Some(true) => api("PATCH", &format!("/nodes/{id}"), Some(json!({ "parent_id": d["id"] })))?,
                Ok(None) => api("PATCH", &format!("/nodes/{id}"), Some(json!({ "parent_id": "root" })))?,
                _ => {
                    let (parent, name) = to.rsplit_once('/').unwrap_or(("", to.as_str()));
                    let pid = node_of(if parent.is_empty() { "/" } else { parent })?.map(|p| p["id"].clone()).unwrap_or(json!("root"));
                    api("PATCH", &format!("/nodes/{id}"), Some(json!({ "parent_id": pid, "name": name })))?
                }
            };
            out.print(&r, || format!("✔ {from} → {to}"));
        }
        CloudCmd::Cp { from, to } => {
            let n = node_of(&from)?.ok_or((2, "Ruta no válida".to_string()))?;
            let dest = node_of(&to)?;
            let r = api("POST", &format!("/nodes/{}/copy", n["id"].as_str().unwrap_or("")), Some(json!({ "parent_id": dest.map(|d| d["id"].clone()).unwrap_or(json!("root")) })))?;
            out.print(&r, || format!("✔ Copiado como {}", r["name"].as_str().unwrap_or("")));
        }
        CloudCmd::Search { query } => {
            let r = api("GET", &format!("/search?q={}", cloud::enc(&query)), None)?;
            out.print(&r, || {
                let items = r["items"].as_array().cloned().unwrap_or_default();
                if items.is_empty() {
                    return format!("Sin resultados para «{query}»");
                }
                items.iter().map(|n| format!("{:>10}  {}", if n["is_dir"].as_bool() == Some(true) { "—".into() } else { human(n["size"].as_u64().unwrap_or(0)) }, n["path_text"].as_str().unwrap_or(n["name"].as_str().unwrap_or("")))).collect::<Vec<_>>().join("\n")
            });
        }
        CloudCmd::Quota => {
            let q = api("GET", "/quota", None)?;
            out.print(&q, || {
                let (u, t) = (q["used_bytes"].as_u64().unwrap_or(0), q["quota_bytes"].as_u64().unwrap_or(1));
                let pct = u as f64 / t.max(1) as f64 * 100.0;
                let bar: String = (0..30).map(|i| if (i as f64) < pct / 100.0 * 30.0 { '█' } else { '░' }).collect();
                format!("{bar} {pct:.1} %\n{} de {} · {} archivos · {} carpetas\nPapelera: {} · Versiones antiguas: {}", human(u), human(t), q["files"], q["folders"], human(q["trash_bytes"].as_u64().unwrap_or(0)), human(q["versions_bytes"].as_u64().unwrap_or(0)))
            });
        }
        CloudCmd::Share { path, password, expires, max_downloads } => {
            let n = node_of(&path)?.ok_or((2, "No se puede compartir la raíz".to_string()))?;
            let r = call("cloud.share", json!({ "node_id": n["id"], "password": password, "expires_in_hours": expires, "max_downloads": max_downloads }))?;
            out.print(&r, || format!("✔ Enlace: {}\n  {}{}{}", r["url"].as_str().unwrap_or(""), if password.is_some() { "con contraseña · " } else { "" }, expires.map(|h| format!("caduca en {h} h · ")).unwrap_or_default(), max_downloads.map(|m| format!("máx. {m} descargas")).unwrap_or_default()));
        }
        CloudCmd::Shares => {
            let r = call("cloud.shares", json!({}))?;
            out.print(&r, || {
                r["items"].as_array().into_iter().flatten().map(|s| format!("{}  {:<28} {}{} · {} descargas{}", s["id"].as_str().unwrap_or(""), s["name"].as_str().unwrap_or(""), if s["revoked"].as_bool() == Some(true) { "REVOCADO" } else { "activo" }, if s["has_password"].as_bool() == Some(true) { " · 🔒" } else { "" }, s["downloads"], s["url"].as_str().map(|u| format!("\n    {u}")).unwrap_or_default())).collect::<Vec<_>>().join("\n")
            });
        }
        CloudCmd::Unshare { id } => {
            let r = api("DELETE", &format!("/shares/{id}"), None)?;
            out.print(&r, || "✔ Enlace revocado".into());
        }
        CloudCmd::Transfers { limit } => {
            let r = call("history.list", json!({ "limit": 1000 }))?;
            let items: Vec<Value> = r["items"].as_array().into_iter().flatten().filter(|h| matches!(h["op"].as_str(), Some("cloud.upload" | "cloud.download" | "cloud.sync" | "cloud.convert"))).take(limit as usize).cloned().collect();
            let v = json!({ "items": items });
            out.print(&v, || {
                items.iter().map(|h| format!("{}  {:<14} {:<10} {:>10}  {}", when(h["finished_ms"].as_u64()), h["op"].as_str().unwrap_or("").trim_start_matches("cloud."), h["state"].as_str().unwrap_or(""), human(h["bytes"].as_u64().unwrap_or(0)), h["message"].as_str().unwrap_or(""))).collect::<Vec<_>>().join("\n")
            });
        }
        CloudCmd::Trash { action, id } => {
            let r = match action.as_str() {
                "list" => api("GET", "/trash", None)?,
                "restore" => api("POST", &format!("/nodes/{}/restore", id.ok_or((2, "Falta el ID".to_string()))?), None)?,
                "purge" => api("DELETE", &format!("/trash/{}", id.ok_or((2, "Falta el ID".to_string()))?), None)?,
                "empty" => api("DELETE", "/trash", None)?,
                _ => return Err((2, "Acciones: list | restore ID | purge ID | empty".into())),
            };
            out.print(&r, || match action.as_str() {
                "list" => r["items"].as_array().into_iter().flatten().map(|n| format!("{}  {:>10}  {}{}", n["id"].as_str().unwrap_or(""), human(n["size"].as_u64().unwrap_or(0)), n["name"].as_str().unwrap_or(""), if n["is_dir"].as_bool() == Some(true) { "/" } else { "" })).collect::<Vec<_>>().join("\n"),
                "restore" => format!("✔ Restaurado: {}", r["name"].as_str().unwrap_or("")),
                _ => format!("✔ Eliminado definitivamente ({} liberados)", human(r["purged_bytes"].as_u64().unwrap_or(0))),
            });
        }
        CloudCmd::Versions { path, restore } => {
            let n = node_of(&path)?.ok_or((2, "Ruta no válida".to_string()))?;
            let id = n["id"].as_str().unwrap_or("");
            if let Some(v) = restore {
                let r = api("POST", &format!("/nodes/{id}/versions/{v}/restore"), None)?;
                out.print(&r, || "✔ Versión restaurada (la actual se conserva en el historial)".into());
            } else {
                let r = api("GET", &format!("/nodes/{id}/versions"), None)?;
                out.print(&r, || r["items"].as_array().into_iter().flatten().map(|v| format!("{} {}  {:>10}  {}  {}", if v["current"].as_bool() == Some(true) { "●" } else { " " }, v["id"].as_str().unwrap_or(""), human(v["size"].as_u64().unwrap_or(0)), v["created_at"].as_str().unwrap_or("").get(..16).unwrap_or("").replace('T', " "), v["device"].as_str().unwrap_or(""))).collect::<Vec<_>>().join("\n"));
            }
        }
        CloudCmd::Sync { add, remote, mode, list, remove, pair, watch, log } => {
            if let Some(local) = add {
                let r = call("cloud.sync.add", json!({ "local": local, "remote_path": remote, "mode": mode }))?;
                out.print(&r, || format!("✔ {} ↔ nube:/{} ({})", r["local"].as_str().unwrap_or(""), r["remote_name"].as_str().unwrap_or(""), r["id"].as_str().unwrap_or("")));
                return Ok(());
            }
            if let Some(id) = remove {
                let r = call("cloud.sync.remove", json!({ "id": id }))?;
                out.print(&r, || "✔ Carpeta quitada de la sincronización (no se ha borrado nada)".into());
                return Ok(());
            }
            if list {
                let r = call("cloud.sync.pairs", json!({}))?;
                out.print(&r, || r["pairs"].as_array().into_iter().flatten().map(|p| format!("{}  {} ↔ /{}  [{}] {} {}", p["id"].as_str().unwrap_or(""), p["local"].as_str().unwrap_or(""), p["remote_name"].as_str().unwrap_or(""), p["mode"].as_str().unwrap_or(""), p["last_status"].as_str().unwrap_or(""), when(p["last_sync_ms"].as_u64()))).collect::<Vec<_>>().join("\n"));
                return Ok(());
            }
            if log {
                let r = call("cloud.sync.log", json!({ "limit": 50 }))?;
                out.print(&r, || r["items"].as_array().into_iter().flatten().map(|l| format!("{}  {:<14} {}  {}", when(l["ts"].as_u64()), l["action"].as_str().unwrap_or(""), l["path"].as_str().unwrap_or(""), l["detail"].as_str().unwrap_or(""))).collect::<Vec<_>>().join("\n"));
                return Ok(());
            }
            loop {
                let st = out.run("cloud.sync", vec![], None, None, json!({ "pair_id": pair }))?;
                out.print(&st.result, || {
                    st.result.as_array().into_iter().flatten().map(|r| {
                        let s = &r["summary"];
                        if s.is_object() {
                            format!("{} /{}: ↑{} ↓{} 🗑{} conflictos {} errores {} · sin cambios {}", match r["status"].as_str() { Some("synced") => "✔", Some("conflicts") => "⚠", _ => "✘" }, r["name"].as_str().unwrap_or(""), s["uploaded"], s["downloaded"], s["deleted_remote"].as_u64().unwrap_or(0) + s["deleted_local"].as_u64().unwrap_or(0), s["conflicts"], s["errors"], s["unchanged"])
                        } else {
                            format!("✘ /{}: {}", r["name"].as_str().unwrap_or(""), clean(r["error"].as_str().unwrap_or("")))
                        }
                    }).collect::<Vec<_>>().join("\n")
                });
                match watch {
                    Some(secs) => std::thread::sleep(std::time::Duration::from_secs(secs.max(5))),
                    None => {
                        if st.state == jobs::State::Failed {
                            let msg = st.errors.first().map(|e| e.error.clone()).unwrap_or(st.message.clone());
                            return Err((code_for(&msg), msg));
                        }
                        break;
                    }
                }
            }
        }
        CloudCmd::Convert { path, to, save, out: dir } => {
            let st = out.run("cloud.convert", vec![], dir.clone(), None, json!({ "remote_path": path, "to": to, "save": save, "dest_dir": dir }))?;
            out.report(&st)?;
        }
        CloudCmd::Sessions => {
            let r = api("GET", "/auth/sessions", None)?;
            out.print(&r, || r["sessions"].as_array().into_iter().flatten().map(|s| format!("{} {}  {:<22} {:<8} último uso {}", if s["current"].as_bool() == Some(true) { "●" } else { " " }, s["id"].as_str().unwrap_or(""), s["device_name"].as_str().unwrap_or(""), s["platform"].as_str().unwrap_or(""), s["last_seen_at"].as_str().unwrap_or("").get(..16).unwrap_or("").replace('T', " "))).collect::<Vec<_>>().join("\n"));
        }
        CloudCmd::Revoke { id } => {
            let r = api("DELETE", &format!("/auth/sessions/{id}"), None)?;
            out.print(&r, || "✔ Sesión revocada".into());
        }
        CloudCmd::DeleteAccount { password_stdin, yes } => {
            if !yes && ask("Se borrarán la cuenta y TODOS sus archivos de la nube. Escribe BORRAR para confirmar: ") != "BORRAR" {
                return Err((2, "Cancelado".into()));
            }
            let pw = read_password("Contraseña: ", password_stdin)?;
            let r = api("POST", "/me/delete", Some(json!({ "password": pw })))?;
            let _ = call("cloud.logout", json!({}));
            out.print(&r, || format!("✔ Cuenta eliminada ({} objetos borrados del almacenamiento)", r["blobs"]));
        }
        CloudCmd::Activity => {
            let r = api("GET", "/activity?limit=40", None)?;
            out.print(&r, || r["items"].as_array().into_iter().flatten().map(|a| format!("{}  {:<10} {}  {}", a["created_at"].as_str().unwrap_or("").get(..16).unwrap_or("").replace('T', " "), a["action"].as_str().unwrap_or(""), a["name"].as_str().unwrap_or(""), a["device"].as_str().unwrap_or(""))).collect::<Vec<_>>().join("\n"));
        }
    }
    Ok(())
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    let json = cli.json;
    let _ = ctrlc::set_handler(|| {
        let id = CURRENT_JOB.load(Ordering::SeqCst);
        if id != 0 {
            jobs::cancel(id);
            eprintln!("\nCancelando…");
        } else {
            std::process::exit(130);
        }
    });
    match run(cli) {
        Ok(()) => ExitCode::SUCCESS,
        Err((code, msg)) => {
            if json {
                println!("{}", json!({ "error": clean(&msg), "code": code }));
            } else {
                eprintln!("error: {}", clean(&msg));
                if code == 7 {
                    eprintln!("sugerencia: fileforge login");
                }
            }
            ExitCode::from(code)
        }
    }
}
