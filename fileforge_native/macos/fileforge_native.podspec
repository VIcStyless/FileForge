Pod::Spec.new do |s|
  s.name             = 'fileforge_native'
  s.version          = '0.1.0'
  s.summary          = 'FileForge Rust conversion engine (FFI).'
  s.homepage         = 'https://github.com/VIcStyless/FileForge'
  s.license          = { :file => '../LICENSE' }
  s.author           = { 'FileForge' => 'fileforge@users.noreply.github.com' }
  s.source           = { :path => '.' }
  s.source_files     = 'Classes/**/*'
  s.dependency 'FlutterMacOS'
  s.platform = :osx, '10.15'

  # The Rust engine uses Security (secure random numbers) and CoreFoundation
  # (time zones) from the system.
  s.frameworks = 'Security', 'CoreFoundation'
  s.libraries = 'c++'

  s.script_phase = {
    :name => 'Build FileForge Rust engine',
    :script => 'sh "$PODS_TARGET_SRCROOT/../tool/build_apple.sh"',
    :execution_position => :before_compile,
    :output_files => ['${BUILT_PRODUCTS_DIR}/libfileforge_engine.a'],
  }
  s.pod_target_xcconfig = {
    'DEFINES_MODULE' => 'YES',
    'EXCLUDED_ARCHS[sdk=iphonesimulator*]' => 'i386',
    'OTHER_LDFLAGS' => '-force_load ${BUILT_PRODUCTS_DIR}/libfileforge_engine.a',
  }
end
