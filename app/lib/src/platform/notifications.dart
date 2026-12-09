import 'dart:io';

import 'package:flutter/foundation.dart';
import 'package:flutter_local_notifications/flutter_local_notifications.dart';

/// Native notifications on every platform (Windows toast, macOS/iOS
/// UserNotifications, Linux freedesktop D-Bus, Android NotificationManager),
/// plus an Android foreground service that keeps long conversions alive.
class Notifications {
  Notifications._();
  static final instance = Notifications._();

  final _plugin = FlutterLocalNotificationsPlugin();
  bool _ready = false;
  bool _fgService = false;
  void Function(String? payload)? onTap;

  static const _channel = AndroidNotificationDetails(
    'fileforge_jobs',
    'Conversiones',
    channelDescription: 'Avisos cuando termina una conversión',
    importance: Importance.defaultImportance,
    priority: Priority.defaultPriority,
  );

  Future<void> init() async {
    try {
      const darwin = DarwinInitializationSettings(
        requestAlertPermission: true,
        requestBadgePermission: false,
        requestSoundPermission: true,
      );
      final ok = await _plugin.initialize(
        settings: InitializationSettings(
          android: const AndroidInitializationSettings('@mipmap/ic_launcher'),
          iOS: darwin,
          macOS: darwin,
          linux: LinuxInitializationSettings(
            defaultActionName: 'Abrir',
            defaultIcon: AssetsLinuxIcon('assets/app_icon.png'),
          ),
          windows: const WindowsInitializationSettings(
            appName: 'FileForge',
            appUserModelId: 'FileForge.FileForge.Desktop',
            guid: '6f1c2a7e-3b9d-4f4e-9a51-6c0f2d7b8e10',
          ),
        ),
        onDidReceiveNotificationResponse: (r) => onTap?.call(r.payload),
      );
      _ready = ok ?? false;
      if (Platform.isAndroid) {
        await _plugin
            .resolvePlatformSpecificImplementation<AndroidFlutterLocalNotificationsPlugin>()
            ?.requestNotificationsPermission();
      }
    } catch (e) {
      debugPrint('notifications unavailable: $e');
    }
  }

  Future<void> show(int id, String title, String body, {String? payload}) async {
    if (!_ready) return;
    try {
      await _plugin.show(
        id: id % 100000 + 10,
        title: title,
        body: body,
        payload: payload,
        notificationDetails: const NotificationDetails(
          android: _channel,
          iOS: DarwinNotificationDetails(),
          macOS: DarwinNotificationDetails(),
          linux: LinuxNotificationDetails(),
          windows: WindowsNotificationDetails(),
        ),
      );
    } catch (e) {
      debugPrint('notification failed: $e');
    }
  }

  /// Android: run conversions under a foreground service (with a progress
  /// notification) so the system does not kill the process in background.
  Future<void> backgroundWork(int active, double progress) async {
    if (!Platform.isAndroid || !_ready) return;
    final android = _plugin.resolvePlatformSpecificImplementation<AndroidFlutterLocalNotificationsPlugin>();
    final details = AndroidNotificationDetails(
      'fileforge_work',
      'Conversión en curso',
      channelDescription: 'Progreso de las conversiones activas',
      importance: Importance.low,
      priority: Priority.low,
      onlyAlertOnce: true,
      ongoing: true,
      showProgress: true,
      maxProgress: 100,
      progress: (progress * 100).round(),
    );
    try {
      if (!_fgService) {
        await android?.startForegroundService(
          id: 1,
          title: 'FileForge',
          body: 'Convirtiendo $active archivo(s)…',
          notificationDetails: details,
          foregroundServiceTypes: {AndroidServiceForegroundType.foregroundServiceTypeDataSync},
        );
        _fgService = true;
      } else {
        await _plugin.show(id: 1, title: 'FileForge', body: 'Convirtiendo $active tarea(s)…', notificationDetails: NotificationDetails(android: details));
      }
    } catch (e) {
      debugPrint('foreground service: $e');
    }
  }

  Future<void> stopBackgroundWork() async {
    if (!_fgService) return;
    _fgService = false;
    await _plugin.resolvePlatformSpecificImplementation<AndroidFlutterLocalNotificationsPlugin>()?.stopForegroundService();
  }
}
