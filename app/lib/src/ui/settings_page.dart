import 'dart:io';

import 'package:file_selector/file_selector.dart';
import 'package:flutter/material.dart';

import '../app_state.dart';
import '../platform/intake.dart';
import 'widgets.dart';

class SettingsPage extends StatefulWidget {
  const SettingsPage({super.key, required this.state});
  final AppState state;

  @override
  State<SettingsPage> createState() => _SettingsPageState();
}

class _SettingsPageState extends State<SettingsPage> {
  AppState get s => widget.state;
  late final _ffmpeg = TextEditingController(text: s.settings.ffmpegPath ?? '');

  Future<void> _save() async {
    await s.saveSettings();
    if (mounted) setState(() {});
  }

  Widget _section(String title, List<Widget> children) => Padding(
        padding: const EdgeInsets.only(bottom: 16),
        child: Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
          Padding(
            padding: const EdgeInsets.only(left: 4, bottom: 8),
            child: Text(title, style: TextStyle(fontWeight: FontWeight.w600, color: Theme.of(context).colorScheme.primary)),
          ),
          Card(child: Column(children: children)),
        ]),
      );

  @override
  Widget build(BuildContext context) {
    final cs = Theme.of(context).colorScheme;
    final cpus = (s.info['cpus'] as int?) ?? Platform.numberOfProcessors;
    return ListenableBuilder(
      listenable: s,
      builder: (context, _) => ListView(
        padding: EdgeInsets.fromLTRB(isMobile ? 16 : 28, isMobile ? 12 : 22, isMobile ? 16 : 28, 28),
        children: [
          if (!isMobile) const PageHeader('Ajustes', 'Apariencia, rendimiento e integración con el sistema'),
          _section('Apariencia', [
            Padding(
              padding: const EdgeInsets.all(14),
              child: SegmentedButton<ThemeMode>(
                segments: const [
                  ButtonSegment(value: ThemeMode.system, label: Text('Sistema'), icon: Icon(Icons.brightness_auto_outlined)),
                  ButtonSegment(value: ThemeMode.light, label: Text('Claro'), icon: Icon(Icons.light_mode_outlined)),
                  ButtonSegment(value: ThemeMode.dark, label: Text('Oscuro'), icon: Icon(Icons.dark_mode_outlined)),
                ],
                selected: {s.settings.themeMode},
                onSelectionChanged: (v) {
                  s.settings.themeMode = v.first;
                  _save();
                },
              ),
            ),
          ]),
          _section('Rendimiento', [
            ListTile(
              title: const Text('Tareas simultáneas'),
              subtitle: Text('${s.settings.maxConcurrency} de $cpus núcleos. Más tareas = más memoria.'),
              trailing: SizedBox(
                width: 200,
                child: Slider.adaptive(
                  value: s.settings.maxConcurrency.toDouble().clamp(1, cpus.clamp(1, 16).toDouble()),
                  min: 1,
                  max: cpus.clamp(2, 16).toDouble(),
                  divisions: cpus.clamp(2, 16) - 1,
                  onChanged: (v) => setState(() => s.settings.maxConcurrency = v.round()),
                  onChangeEnd: (_) => _save(),
                ),
              ),
            ),
            ListTile(
              title: const Text('Memoria máxima por imagen'),
              subtitle: Text('${s.settings.maxImageMb} MB — las imágenes más grandes se rechazan en lugar de agotar la memoria.'),
              trailing: DropdownButton<int>(
                value: s.settings.maxImageMb,
                underline: const SizedBox(),
                items: [256, 512, 1024, 2048, 4096].map((v) => DropdownMenuItem(value: v, child: Text('$v MB'))).toList(),
                onChanged: (v) {
                  s.settings.maxImageMb = v!;
                  _save();
                },
              ),
            ),
          ]),
          if (isDesktop)
            _section('FFmpeg (audio y vídeo)', [
              ListTile(
                leading: Icon(s.ffmpegAvailable ? Icons.check_circle_rounded : Icons.error_outline,
                    color: s.ffmpegAvailable ? const Color(0xFF16A34A) : cs.error),
                title: Text(s.ffmpegAvailable ? 'FFmpeg detectado' : 'FFmpeg no encontrado'),
                subtitle: Text([
                  s.ffmpegVersion ?? 'Instálalo (winget install ffmpeg · brew install ffmpeg · apt/pacman) o indica la ruta.',
                  if (s.hwEncoders.isNotEmpty) 'Codificadores por hardware: ${s.hwEncoders.join(', ')}',
                ].join('\n')),
              ),
              Padding(
                padding: const EdgeInsets.fromLTRB(16, 0, 16, 14),
                child: Row(children: [
                  Expanded(
                    child: TextField(
                      controller: _ffmpeg,
                      decoration: const InputDecoration(labelText: 'Ruta a ffmpeg (vacío = automático)'),
                      onSubmitted: (v) {
                        s.settings.ffmpegPath = v.trim();
                        _save();
                      },
                    ),
                  ),
                  const SizedBox(width: 8),
                  OutlinedButton(
                    onPressed: () async {
                      final f = await openFile();
                      if (f != null) {
                        _ffmpeg.text = f.path;
                        s.settings.ffmpegPath = f.path;
                        _save();
                      }
                    },
                    child: const Text('Buscar'),
                  ),
                ]),
              ),
            ]),
          _section('Archivos y sistema', [
            if (isDesktop)
              ListTile(
                title: const Text('Carpeta de destino predeterminada'),
                subtitle: Text(s.settings.outputDir ?? 'Junto a cada archivo original'),
                trailing: Wrap(children: [
                  TextButton(
                    onPressed: () async {
                      final d = await pickFolder();
                      if (d != null) {
                        s.settings.outputDir = d;
                        _save();
                      }
                    },
                    child: const Text('Cambiar'),
                  ),
                  if (s.settings.outputDir != null)
                    TextButton(
                      onPressed: () {
                        s.settings.outputDir = null;
                        _save();
                      },
                      child: const Text('Restablecer'),
                    ),
                ]),
              ),
            SwitchListTile.adaptive(
              title: const Text('Notificaciones del sistema'),
              subtitle: const Text('Avisar cuando termine una conversión'),
              value: s.settings.notifications,
              onChanged: (v) {
                s.settings.notifications = v;
                _save();
              },
            ),
            if (isDesktop) ...[
              SwitchListTile.adaptive(
                title: const Text('Seguir en la bandeja al cerrar'),
                subtitle: const Text('Las conversiones continúan en segundo plano'),
                value: s.settings.closeToTray,
                onChanged: (v) {
                  s.settings.closeToTray = v;
                  _save();
                },
              ),
              SwitchListTile.adaptive(
                title: Text(Platform.isMacOS ? 'Mostrar en Finder al terminar' : 'Mostrar en la carpeta al terminar'),
                value: s.settings.openWhenDone,
                onChanged: (v) {
                  s.settings.openWhenDone = v;
                  _save();
                },
              ),
            ],
          ]),
          _section('Acerca de', [
            ListTile(
              leading: Image.asset('assets/app_icon.png', width: 36),
              title: const Text('FileForge 0.1.0'),
              subtitle: Text('Motor ${s.info['version'] ?? '—'} (Rust) · ${Platform.operatingSystem} ${Platform.operatingSystemVersion}'),
            ),
            ListTile(
              title: const Text('Datos de la app'),
              subtitle: Text(s.dataDir.path),
              trailing: isDesktop ? OutputActions(s.dataDir.path) : null,
            ),
            ListTile(
              title: const Text('Licencias'),
              trailing: const Icon(Icons.chevron_right_rounded),
              onTap: () => showLicensePage(context: context, applicationName: 'FileForge', applicationVersion: '0.1.0'),
            ),
          ]),
        ],
      ),
    );
  }
}
