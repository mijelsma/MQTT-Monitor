import AppKit
import ApplicationServices

func attribute(_ element: AXUIElement, _ key: String) -> CFTypeRef? {
    var value: CFTypeRef?
    guard AXUIElementCopyAttributeValue(element, key as CFString, &value) == .success else { return nil }
    return value
}

func text(_ element: AXUIElement, _ key: String) -> String? {
    attribute(element, key) as? String
}

func find(_ element: AXUIElement, key: String, value: String) -> AXUIElement? {
    if text(element, key) == value { return element }
    for child in attribute(element, "AXChildren") as? [AXUIElement] ?? [] {
        if let match = find(child, key: key, value: value) { return match }
    }
    return nil
}

func measure() -> Bool {
    let args = CommandLine.arguments
    guard args.count == 4, let pid = Int32(args[1]), AXIsProcessTrusted(),
          NSRunningApplication(processIdentifier: pid)?.bundleIdentifier == "com.micheljelsma.mqttmonitor.rust"
    else { return false }
    let app = AXUIElementCreateApplication(pid)
    guard let window = (attribute(app, "AXWindows") as? [AXUIElement])?.first else { return false }
    switch args[2] {
    case "count":
        guard find(window, key: "AXValue", value: args[3]) != nil,
              find(window, key: "AXValue", value: "Connected") != nil,
              let count = find(window, key: "AXIdentifier", value: "message-count"),
              let value = text(count, "AXValue")
        else { return false }
        let countText = value.components(separatedBy: " msgs")[0]
        print(countText.filter(\.isNumber))
        return true
    case "toggle":
        guard let header = find(window, key: "AXDescription", value: args[3]),
              let before = text(header, "AXValue")
        else { return false }
        let expected = before == "Expanded" ? "Collapsed" : "Expanded"
        let start = ContinuousClock.now
        guard AXUIElementPerformAction(header, kAXPressAction as CFString) == .success else { return false }
        while start.duration(to: .now) < .seconds(3) {
            if let current = find(window, key: "AXDescription", value: args[3]), text(current, "AXValue") == expected {
                let elapsed = start.duration(to: .now).components
                print(Double(elapsed.seconds) * 1000 + Double(elapsed.attoseconds) / 1e15)
                return true
            }
            Thread.sleep(forTimeInterval: 0.01)
        }
        return false
    default:
        return false
    }
}

if !measure() {
    fputs("Could not read the connected Rust window or toggle its inspector. Check the app, broker and Accessibility permission.\n", stderr)
    exit(1)
}
