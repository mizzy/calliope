import Cocoa
import InputMethodKit

guard let connectionName = Bundle.main.object(forInfoDictionaryKey: "InputMethodConnectionName") as? String,
      let bundleIdentifier = Bundle.main.bundleIdentifier else {
    NSLog("Calliope: missing input method bundle metadata.")
    exit(1)
}

// Keep the server alive for the lifetime of the process.
guard let server = IMKServer(name: connectionName, bundleIdentifier: bundleIdentifier) else {
    NSLog("Calliope: failed to create the input method server.")
    exit(1)
}

NSApplication.shared.run()
