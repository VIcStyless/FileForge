import 'dart:io';

import 'package:file_selector/file_selector.dart';
import 'package:fluent_ui/fluent_ui.dart';
import 'package:flutter/material.dart' as m show ThemeMode;
import 'package:flutter/services.dart';

import 'cloud_page.dart';
import 'common.dart';
import 'home_page.dart' show syncLabel;

const _accents = [0xFF6D3DF0, 0xFF0078D4, 0xFF0099BC, 0xFF00B294, 0xFF10893E, 0xFFCA5010, 0xFFE81123, 0xFFC239B3, 0xFF767676];

class SettingsPage extends StatefulWidget {
  const SettingsPage({super.key, required this.state});
  final AppState state;
  @override
  State<SettingsPage> createState() => _SettingsPageState();
}

class _SettingsPageState extends State<SettingsPage> {
  AppState get s => widget.state;
  Future<dynamic>? _sessions;
  Future<dynamic>? _doctor;

  @override
  void initState() {
    super.initState();
    _doctor = s.call('doctor');
    if (s.loggedIn) _sessions = s.api('GET', '/auth/sessions');
  }

  Future<void> _save() => s.saveSettings();

  Widget _row(String title, String? sub, Widget trailing) => Padding(
        padding: const EdgeInsets.symmetric(vertical: 6),
        child: Row(children: [
          Expanded(
            child: Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
              Text(title),
              if (sub != null) Text(sub, style: TextStyle(fontSize: 12, color: FluentTheme.of(context).resources.textFillColorSecondary)),
            ]),
          ),
          trailing,
        ]),
      );

  Future<void> _changePassword() async {
    final cur = TextEditingController(), nw = TextEditingController();
    final ok = await showDialog<bool>(
      context: context,
      builder: (c) => ContentDialog(
        title: const Text('Cambiar contraseña'),
        content: Column(mainAxisSize: MainAxisSize.min, children: [
          InfoLabel(label: 'Contraseña actual', child: PasswordBox(controller: cur)),
          const SizedBox(height: 10),
          InfoLabel(label: 'Nueva contraseña (mín. 10)', child: PasswordBox(controller: nw)),
          const SizedBox(height: 8),
          const Text('Se cerrará la sesión en tus otros dispositivos.', style: TextStyle(fontSize: 12)),
        ]),
        actions: [Button(child: const Text('Cancelar'), onPressed: () => Navigator.pop(c, false)), FilledButton(child: const Text('Cambiar'), onPressed: () => Navigator.pop(c, true))],
      ),
    );
    if (ok != true) return;
    try {
      final r = await s.api('POST', '/auth/password', {'current_password': cur.text, 'new_password': nw.text}) as Map;
      if (mounted) showOk(context, 'Contraseña cambiada', '${r['other_sessions_revoked']} sesión(es) cerradas en otros dispositivos');
      setState(() => _sessions = s.api('GET', '/auth/sessions'));
    } on EngineError catch (e) {
      if (mounted) showError(context, e.message);
    }
  }

  Future<void> _recoveryCodes() async {
    final pw = await prompt(context, 'Confirma tu contraseña', ok: 'Generar códigos nuevos', placeholder: 'Contraseña');
    if (pw == null || pw.isEmpty) return;
    try {
      final r = await s.api('POST', '/auth/recovery-codes', {'password': pw}) as Map;
      final codes = (r['recovery_codes'] as List).cast<String>();
      if (!mounted) return;
      await showDialog<void>(
        context: context,
        builder: (c) => ContentDialog(
          title: const Text('Nuevos códigos de recuperación'),
          content: SelectableText(codes.join('\n'), style: const TextStyle(fontFamily: 'monospace', fontSize: 15)),
          actions: [Button(child: const Text('Copiar'), onPressed: () => Clipboard.setData(ClipboardData(text: codes.join('\n')))), FilledButton(child: const Text('Listo'), onPressed: () => Navigator.pop(c))],
        ),
      );
    } on EngineError catch (e) {
      if (mounted) showError(context, e.message);
    }
  }

  Future<void> _addPair() async {
    final local = await getDirectoryPath(confirmButtonText: 'Sincronizar esta carpeta');
    if (local == null || !mounted) return;
    final remote = await pickCloudFolder(context, s, title: 'Carpeta de la nube para «${local.split(Platform.pathSeparator).last}»');
    if (remote == null) return;
    String mode = 'two_way';
    if (!mounted) return;
    final ok = await showDialog<bool>(
      context: context,
      builder: (c) => StatefulBuilder(
        builder: (c, set) => ContentDialog(
          title: const Text('Modo de sincronización'),
          content: RadioGroup<String>(
            groupValue: mode,
            onChanged: (v) => set(() => mode = v ?? mode),
            child: const Column(mainAxisSize: MainAxisSize.min, crossAxisAlignment: CrossAxisAlignment.start, children: [
              RadioButton<String>(value: 'two_way', content: Text('Bidireccional (recomendado)')),
              SizedBox(height: 6),
              RadioButton<String>(value: 'upload', content: Text('Solo subir (copia de seguridad en la nube)')),
              SizedBox(height: 6),
              RadioButton<String>(value: 'download', content: Text('Solo descargar (espejo local)')),
              SizedBox(height: 10),
              Text('Los conflictos nunca se sobrescriben: se conservan ambas versiones.', style: TextStyle(fontSize: 12)),
            ]),
          ),
          actions: [Button(child: const Text('Cancelar'), onPressed: () => Navigator.pop(c, false)), FilledButton(child: const Text('Añadir'), onPressed: () => Navigator.pop(c, true))],
        ),
      ),
    );
    if (ok != true) return;
    try {
      await s.call('cloud.sync.add', {'local': local, if (remote.isNotEmpty) 'remote_id': remote else 'remote_path': '/${local.split(Platform.pathSeparator).last}', 'mode': mode});
      await s.refreshCloud();
      await s.run('cloud.sync', const [], const {}, useDefaultDir: false);
    } on EngineError catch (e) {
      if (mounted) showError(context, e.message);
    }
  }

  @override
  Widget build(BuildContext context) {
    return ListenableBuilder(
      listenable: s,
      builder: (context, _) {
        final t = FluentTheme.of(context);
        final st = s.settings;
        return FfPage(
          title: 'Configuración',
          child: ListView(children: [
            SectionCard(
              title: 'Apariencia',
              child: Column(children: [
                _row('Tema', null, ComboBox<m.ThemeMode>(value: st.themeMode, items: const [ComboBoxItem(value: m.ThemeMode.system, child: Text('Según el sistema')), ComboBoxItem(value: m.ThemeMode.light, child: Text('Claro')), ComboBoxItem(value: m.ThemeMode.dark, child: Text('Oscuro'))], onChanged: (v) {
                  st.themeMode = v!;
                  _save();
                })),
                _row('Color de acento', null, Wrap(spacing: 6, children: [
                  for (final a in _accents)
                    GestureDetector(
                      onTap: () {
                        st.accent = a;
                        _save();
                      },
                      child: Container(width: 24, height: 24, decoration: BoxDecoration(color: Color(a), shape: BoxShape.circle, border: Border.all(color: st.accent == a ? t.resources.textFillColorPrimary : Colors.transparent, width: 2))),
                    ),
                ])),
                if (Platform.isWindows || Platform.isMacOS) _row('Mica / Acrylic', 'Fondo translúcido del sistema', ToggleSwitch(checked: st.mica, onChanged: (v) {
                  st.mica = v;
                  _save();
                })),
              ]),
            ),
            const SizedBox(height: 12),
            SectionCard(
              title: 'Cuenta de FileForge Cloud',
              child: !s.loggedIn
                  ? Row(children: [const Expanded(child: Text('No has iniciado sesión. Tu cuenta de FileForge es independiente de cualquier otra.')), FilledButton(child: const Text('Iniciar sesión'), onPressed: () => s.navigate.value = 'cloud')])
                  : Column(crossAxisAlignment: CrossAxisAlignment.stretch, children: [
                      _row('${s.user['display_name']}', '${s.user['email']} · ${s.cloudServer}', Button(child: const Text('Cambiar nombre'), onPressed: () async {
                        final n = await prompt(context, 'Nombre visible', initial: '${s.user['display_name']}');
                        if (n == null || n.isEmpty) return;
                        await s.api('PATCH', '/me', {'display_name': n});
                        await s.call('cloud.login', {}).catchError((_) => null);
                        s.refreshCloud();
                      })),
                      _row('Espacio', s.quota == null ? null : '${fmtBytes(s.quota!['used_bytes'] as num)} de ${fmtBytes(s.quota!['quota_bytes'] as num)} · máx. ${fmtBytes(s.quota!['max_file_bytes'] as num?)} por archivo', const SizedBox()),
                      Wrap(spacing: 8, runSpacing: 8, children: [
                        Button(onPressed: _changePassword, child: const Text('Cambiar contraseña')),
                        Button(onPressed: _recoveryCodes, child: const Text('Nuevos códigos de recuperación')),
                        Button(child: const Text('Cerrar sesión en los demás dispositivos'), onPressed: () async {
                          final r = await s.api('POST', '/auth/sessions/revoke-others') as Map;
                          if (context.mounted) showOk(context, '${r['revoked']} sesión(es) cerradas');
                          setState(() => _sessions = s.api('GET', '/auth/sessions'));
                        }),
                        Button(child: const Text('Cerrar sesión'), onPressed: () async {
                          if (await confirm(context, 'Cerrar sesión', 'Se cerrará la sesión en este dispositivo (también para la CLI de este equipo).', ok: 'Cerrar sesión')) await s.logout();
                        }),
                        Button(
                          child: Text('Eliminar cuenta', style: TextStyle(color: Colors.red)),
                          onPressed: () async {
                            if (!await confirm(context, 'Eliminar la cuenta', 'Se borrarán la cuenta, todos los archivos, versiones y enlaces de la nube. No se puede deshacer. Tus archivos locales no se tocan.', ok: 'Continuar', danger: true)) return;
                            if (!context.mounted) return;
                            final pw = await prompt(context, 'Confirma con tu contraseña', ok: 'Eliminar definitivamente', placeholder: 'Contraseña');
                            if (pw == null || pw.isEmpty) return;
                            try {
                              await s.api('POST', '/me/delete', {'password': pw});
                              await s.logout();
                              if (context.mounted) showOk(context, 'Cuenta eliminada');
                            } on EngineError catch (e) {
                              if (context.mounted) showError(context, e.message);
                            }
                          },
                        ),
                      ]),
                      const SizedBox(height: 12),
                      Text('Sesiones y dispositivos', style: t.typography.bodyStrong),
                      FutureBuilder(
                        future: _sessions ??= s.api('GET', '/auth/sessions'),
                        builder: (context, snap) {
                          if (!snap.hasData) return const Padding(padding: EdgeInsets.all(8), child: ProgressBar());
                          final ss = ((snap.data as Map)['sessions'] as List).cast<Map<String, dynamic>>();
                          return Column(children: [
                            for (final x in ss)
                              ListTile(
                                leading: Icon(x['platform'] == 'android' || x['platform'] == 'ios' ? FluentIcons.cell_phone : FluentIcons.laptop_selected, size: 18),
                                title: Text('${x['device_name']}${x['current'] == true ? ' (este dispositivo)' : ''}'),
                                subtitle: Text('${x['platform']} · último uso ${fmtDate(parseDate(x['last_seen_at']))}${x['ip'] != null ? ' · ${x['ip']}' : ''}', style: const TextStyle(fontSize: 11)),
                                trailing: x['current'] == true
                                    ? null
                                    : Button(child: const Text('Revocar'), onPressed: () async {
                                        await s.api('DELETE', '/auth/sessions/${x['id']}');
                                        setState(() => _sessions = s.api('GET', '/auth/sessions'));
                                      }),
                              ),
                          ]);
                        },
                      ),
                    ]),
            ),
            const SizedBox(height: 12),
            SectionCard(
              title: 'Sincronización',
              trailing: s.loggedIn ? Button(onPressed: _addPair, child: const Text('Añadir carpeta')) : null,
              child: Column(crossAxisAlignment: CrossAxisAlignment.stretch, children: [
                _row('Sincronización automática', 'Revisa cambios en ambos lados periódicamente mientras la app está abierta', ComboBox<int>(value: st.autoSyncMinutes, items: const [ComboBoxItem(value: 0, child: Text('Manual')), ComboBoxItem(value: 5, child: Text('Cada 5 min')), ComboBoxItem(value: 15, child: Text('Cada 15 min')), ComboBoxItem(value: 60, child: Text('Cada hora'))], onChanged: (v) {
                  st.autoSyncMinutes = v!;
                  _save();
                })),
                if (s.syncPairs.isEmpty) Text(s.loggedIn ? 'Ninguna carpeta configurada.' : 'Inicia sesión para sincronizar carpetas entre dispositivos.', style: TextStyle(color: t.resources.textFillColorSecondary)),
                for (final pr in s.syncPairs)
                  Card(
                    margin: const EdgeInsets.only(top: 8),
                    child: Row(children: [
                      Icon(pr['paused'] == true ? FluentIcons.pause : FluentIcons.sync, color: t.accentColor),
                      const SizedBox(width: 12),
                      Expanded(
                        child: Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
                          Text('${pr['local']}  ⇄  nube:/${pr['remote_name']}', style: t.typography.bodyStrong, overflow: TextOverflow.ellipsis),
                          Text('${switch (pr['mode']) { 'upload' => 'Solo subir', 'download' => 'Solo descargar', _ => 'Bidireccional' }} · ${syncLabel(pr)}', style: TextStyle(fontSize: 12, color: t.resources.textFillColorSecondary)),
                        ]),
                      ),
                      IconButton(icon: const Icon(FluentIcons.sync), onPressed: () => s.run('cloud.sync', const [], {'pair_id': pr['id']}, useDefaultDir: false)),
                      IconButton(icon: Icon(pr['paused'] == true ? FluentIcons.play : FluentIcons.pause), onPressed: () async {
                        await s.call('cloud.sync.update', {'id': pr['id'], 'paused': pr['paused'] != true});
                        s.refreshCloud(withQuota: false);
                      }),
                      IconButton(icon: const Icon(FluentIcons.delete), onPressed: () async {
                        if (!await confirm(context, 'Dejar de sincronizar', 'No se borra ningún archivo, ni local ni en la nube.', ok: 'Quitar')) return;
                        await s.call('cloud.sync.remove', {'id': pr['id']});
                        s.refreshCloud(withQuota: false);
                      }),
                    ]),
                  ),
              ]),
            ),
            const SizedBox(height: 12),
            SectionCard(
              title: 'Explorador y conversión',
              child: Column(children: [
                _row('Confirmar antes de eliminar', null, ToggleSwitch(checked: st.confirmDelete, onChanged: (v) {
                  st.confirmDelete = v;
                  _save();
                })),
                _row('Mostrar archivos ocultos', null, ToggleSwitch(checked: st.showHidden, onChanged: (v) {
                  st.showHidden = v;
                  _save();
                })),
                _row('Trabajos simultáneos', 'Conversiones en paralelo', SizedBox(width: 140, child: NumberBox<int>(value: st.maxConcurrency, min: 1, max: 16, mode: SpinButtonPlacementMode.inline, onChanged: (v) {
                  st.maxConcurrency = v ?? 2;
                  _save();
                }))),
                _row('Carpeta de salida', st.outputDir ?? 'Junto a cada archivo original', Row(mainAxisSize: MainAxisSize.min, children: [
                  Button(child: const Text('Elegir…'), onPressed: () async {
                    final d = await getDirectoryPath();
                    if (d != null) {
                      st.outputDir = d;
                      _save();
                    }
                  }),
                  if (st.outputDir != null) IconButton(icon: const Icon(FluentIcons.clear), onPressed: () {
                    st.outputDir = null;
                    _save();
                  }),
                ])),
                _row('FFmpeg', st.ffmpegPath ?? (s.ffmpegAvailable ? 'Detectado automáticamente' : 'No encontrado'), Button(child: const Text('Elegir ejecutable…'), onPressed: () async {
                  final f = await openFile();
                  if (f != null) {
                    st.ffmpegPath = f.path;
                    _save();
                  }
                })),
                _row('LibreOffice (opcional)', st.sofficePath ?? 'Para DOCX/PPTX → PDF con maquetación exacta', Button(child: const Text('Elegir soffice…'), onPressed: () async {
                  final f = await openFile();
                  if (f != null) {
                    st.sofficePath = f.path;
                    _save();
                  }
                })),
                _row('Notificaciones al terminar', null, ToggleSwitch(checked: st.notifications, onChanged: (v) {
                  st.notifications = v;
                  _save();
                })),
                _row('Abrir la carpeta al terminar', null, ToggleSwitch(checked: st.openWhenDone, onChanged: (v) {
                  st.openWhenDone = v;
                  _save();
                })),
                if (isDesktop) _row('Seguir en la bandeja al cerrar', 'Los trabajos continúan en segundo plano', ToggleSwitch(checked: st.closeToTray, onChanged: (v) {
                  st.closeToTray = v;
                  _save();
                })),
              ]),
            ),
            const SizedBox(height: 12),
            SectionCard(
              title: 'Acerca de FileForge',
              child: FutureBuilder(
                future: _doctor,
                builder: (context, snap) {
                  final d = (snap.data as Map?)?.cast<String, dynamic>();
                  String tool(String k) => d == null ? '…' : ((d[k] as Map)['found'] == true ? '✔ ${(d[k] as Map)['version'] ?? ''}' : '✘ no encontrado');
                  return Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
                    Text('FileForge ${d?['version'] ?? ''} · ${d?['os'] ?? ''}/${d?['arch'] ?? ''} · ${d?['cpus'] ?? ''} CPU', style: t.typography.bodyStrong),
                    const SizedBox(height: 6),
                    Text('FFmpeg: ${tool('ffmpeg')}', style: const TextStyle(fontSize: 12)),
                    Text('LibreOffice: ${tool('libreoffice')}', style: const TextStyle(fontSize: 12)),
                    Text('Poppler (pdftoppm): ${tool('pdftoppm')}', style: const TextStyle(fontSize: 12)),
                    Text('Datos compartidos con la CLI: ${d?['data_dir'] ?? ''}', style: const TextStyle(fontSize: 12)),
                    const SizedBox(height: 8),
                    const Text('Interfaz Flutter compilada a código nativo, motor Rust por FFI y la misma CLI: `fileforge --help`.', style: TextStyle(fontSize: 12)),
                    const SizedBox(height: 8),
                    HyperlinkButton(child: const Text('github.com/VIcStyless/FileForge'), onPressed: () => openWithSystem('https://github.com/VIcStyless/FileForge')),
                  ]);
                },
              ),
            ),
            const SizedBox(height: 24),
          ]),
        );
      },
    );
  }
}
