import Cocoa
import FlutterMacOS

/// Finder integration: "Open With → FileForge", drops on the Dock icon and
/// double-clicks on associated documents arrive as Apple Events here and are
/// forwarded to Dart on the `dev.fileforge/intake` channel.
@main
class AppDelegate: FlutterAppDelegate {
  private var pending: [String] = []
  private var channel: FlutterMethodChannel?

  // Keep running in the menu bar/tray while conversions finish.
  override func applicationShouldTerminateAfterLastWindowClosed(_ sender: NSApplication) -> Bool {
    return false
  }

  override func applicationSupportsSecureRestorableState(_ app: NSApplication) -> Bool {
    return true
  }

  override func applicationShouldHandleReopen(_ sender: NSApplication, hasVisibleWindows flag: Bool) -> Bool {
    if !flag { mainFlutterWindow?.makeKeyAndOrderFront(nil) }
    return true
  }

  func attach(controller: FlutterViewController) {
    let ch = FlutterMethodChannel(name: "dev.fileforge/intake", binaryMessenger: controller.engine.binaryMessenger)
    ch.setMethodCallHandler { [weak self] call, result in
      guard let self = self else { return }
      if call.method == "initialFiles" {
        result(self.pending)
        self.pending.removeAll()
      } else {
        result(FlutterMethodNotImplemented)
      }
    }
    channel = ch
  }

  override func application(_ application: NSApplication, open urls: [URL]) {
    let paths = urls.filter { $0.isFileURL }.map { $0.path }
    if paths.isEmpty { return }
    if let ch = channel {
      ch.invokeMethod("files", arguments: paths)
    } else {
      pending.append(contentsOf: paths)
    }
    mainFlutterWindow?.makeKeyAndOrderFront(nil)
  }
}
