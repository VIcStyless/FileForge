import 'dart:io';

import 'package:flutter/cupertino.dart';
import 'package:flutter/material.dart';

const brand = Color(0xFF6D3DF0);
const brandAccent = Color(0xFFFF8A1F);

/// Fluent-inspired theme shared by every platform: same palette and shapes,
/// platform fonts and densities.
ThemeData buildTheme(Brightness b, {required bool translucent}) {
  final dark = b == Brightness.dark;
  final scheme = ColorScheme.fromSeed(seedColor: brand, brightness: b).copyWith(
    primary: dark ? const Color(0xFFA98BFF) : brand,
    tertiary: brandAccent,
    surface: dark ? const Color(0xFF1E1E24) : const Color(0xFFFBFBFD),
  );
  final radius = BorderRadius.circular(Platform.isIOS ? 14 : 10);
  final base = ThemeData(
    useMaterial3: true,
    colorScheme: scheme,
    brightness: b,
    fontFamily: Platform.isWindows ? 'Segoe UI Variable Text' : null,
    visualDensity: Platform.isAndroid || Platform.isIOS ? VisualDensity.standard : VisualDensity.compact,
    scaffoldBackgroundColor: translucent ? Colors.transparent : (dark ? const Color(0xFF16161B) : const Color(0xFFF1F1F5)),
    splashFactory: Platform.isIOS ? NoSplash.splashFactory : InkSparkle.splashFactory,
  );
  return base.copyWith(
    cardTheme: CardThemeData(
      elevation: 0,
      margin: EdgeInsets.zero,
      color: dark ? Colors.white.withValues(alpha: 0.045) : Colors.white.withValues(alpha: 0.82),
      shape: RoundedRectangleBorder(
        borderRadius: radius,
        side: BorderSide(color: dark ? Colors.white.withValues(alpha: 0.07) : Colors.black.withValues(alpha: 0.06)),
      ),
    ),
    filledButtonTheme: FilledButtonThemeData(
      style: FilledButton.styleFrom(shape: RoundedRectangleBorder(borderRadius: radius), padding: const EdgeInsets.symmetric(horizontal: 18, vertical: 14)),
    ),
    outlinedButtonTheme: OutlinedButtonThemeData(
      style: OutlinedButton.styleFrom(shape: RoundedRectangleBorder(borderRadius: radius), padding: const EdgeInsets.symmetric(horizontal: 16, vertical: 14)),
    ),
    inputDecorationTheme: InputDecorationTheme(
      filled: true,
      fillColor: dark ? Colors.white.withValues(alpha: 0.05) : Colors.white,
      border: OutlineInputBorder(borderRadius: radius, borderSide: BorderSide(color: scheme.outlineVariant)),
      enabledBorder: OutlineInputBorder(borderRadius: radius, borderSide: BorderSide(color: scheme.outlineVariant)),
      isDense: true,
    ),
    snackBarTheme: SnackBarThemeData(behavior: SnackBarBehavior.floating, shape: RoundedRectangleBorder(borderRadius: radius)),
    progressIndicatorTheme: ProgressIndicatorThemeData(linearTrackColor: scheme.primary.withValues(alpha: 0.15)),
    pageTransitionsTheme: const PageTransitionsTheme(builders: {
      TargetPlatform.android: PredictiveBackPageTransitionsBuilder(),
      TargetPlatform.iOS: CupertinoPageTransitionsBuilder(),
      TargetPlatform.macOS: CupertinoPageTransitionsBuilder(),
      TargetPlatform.windows: FadeForwardsPageTransitionsBuilder(),
      TargetPlatform.linux: FadeForwardsPageTransitionsBuilder(),
    }),
  );
}
