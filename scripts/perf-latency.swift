// Keystroke-to-frame latency of a running app, measured from outside it so
// every editor is timed the same way.
//
// Usage: perf-latency [-v] <app name or bundle id> [presses] [type|page]
//
// With -v it prints every press with its latency and the bounding box of the
// pixels it changed (one box around all changes in the frame).
//
// Brings the app to the front, places its front window at a fixed size on
// the main display, then alternately types `a` and Backspace into it as
// system keyboard events, or with `page` presses Page Down and Page Up. ScreenCaptureKit captures the window at up to
// 120 Hz; a press's latency is from posting the key to the display time of
// the first frame whose pixels differ from the frame before the key. Any
// change counts, so keep the mouse still. Each press first waits for late
// repaints of the previous one (highlighting, gutters), then comes shortly
// after the window's last change, early in the gap a blinking caret leaves
// before its next toggle.
//
// Needs Screen Recording, Accessibility, and Automation of System Events for
// the terminal that runs it.

import AppKit
import CoreMedia
import ScreenCaptureKit

let keyA: CGKeyCode = 0x00
let keyDelete: CGKeyCode = 0x33
let keyPageDown: CGKeyCode = 0x79
let keyPageUp: CGKeyCode = 0x74
let warmupPresses = 6
let frameTimeout = 1.0
/// How long late repaints of a press can take.
let settleTime = 1.0
/// How long after the window's last change a press comes, within the gap
/// caret blinking leaves between toggles; random so presses fall at every
/// phase of the display refresh.
let quietRange = 0.25...0.3
/// How late past its moment a press may still come.
let quietSlack = 0.04
/// How long without a change means the caret is not blinking.
let staticTime = 1.5
let quietLimit = 5.0
/// Where every app's front window is placed, in points on the main display,
/// so each is measured at the same size and refresh rate.
let windowOrigin = (x: 100, y: 100)
let windowSize = (width: 1200, height: 800)
/// Pixels left out of comparisons at each edge of the window, where window
/// edges can change on every frame with nothing drawn.
let edgeMargin = 8

func fail(_ message: String) -> Never {
    FileHandle.standardError.write(Data("perf-latency: \(message)\n".utf8))
    exit(1)
}

let timebase: mach_timebase_info_data_t = {
    var info = mach_timebase_info_data_t()
    mach_timebase_info(&info)
    return info
}()

func milliseconds(_ ticks: UInt64) -> Double {
    Double(ticks) * Double(timebase.numer) / Double(timebase.denom) / 1_000_000
}

/// Whether two captured BGRA frames show the same pixels inside the edge
/// margin.
func samePixels(_ a: CVPixelBuffer, _ b: CVPixelBuffer) -> Bool {
    if a === b { return true }
    let width = CVPixelBufferGetWidth(a)
    let height = CVPixelBufferGetHeight(a)
    guard width == CVPixelBufferGetWidth(b), height == CVPixelBufferGetHeight(b),
        width > 2 * edgeMargin, height > 2 * edgeMargin
    else { return false }
    CVPixelBufferLockBaseAddress(a, .readOnly)
    CVPixelBufferLockBaseAddress(b, .readOnly)
    defer {
        CVPixelBufferUnlockBaseAddress(a, .readOnly)
        CVPixelBufferUnlockBaseAddress(b, .readOnly)
    }
    guard let baseA = CVPixelBufferGetBaseAddress(a), let baseB = CVPixelBufferGetBaseAddress(b) else {
        return false
    }
    let rowA = CVPixelBufferGetBytesPerRow(a)
    let rowB = CVPixelBufferGetBytesPerRow(b)
    let offset = edgeMargin * 4
    let length = (width - 2 * edgeMargin) * 4
    for y in edgeMargin..<(height - edgeMargin)
    where memcmp(baseA + y * rowA + offset, baseB + y * rowB + offset, length) != 0 {
        return false
    }
    return true
}

/// The bounding box of the pixels that differ between two captured BGRA
/// frames of the same size, inside the edge margin, as `x0-x1 y0-y1`.
func changedBounds(_ a: CVPixelBuffer, _ b: CVPixelBuffer) -> String {
    CVPixelBufferLockBaseAddress(a, .readOnly)
    CVPixelBufferLockBaseAddress(b, .readOnly)
    defer {
        CVPixelBufferUnlockBaseAddress(a, .readOnly)
        CVPixelBufferUnlockBaseAddress(b, .readOnly)
    }
    guard let baseA = CVPixelBufferGetBaseAddress(a), let baseB = CVPixelBufferGetBaseAddress(b) else {
        return "?"
    }
    let width = CVPixelBufferGetWidth(a)
    let height = CVPixelBufferGetHeight(a)
    let rowA = CVPixelBufferGetBytesPerRow(a)
    let rowB = CVPixelBufferGetBytesPerRow(b)
    var (minX, minY, maxX, maxY) = (width, height, -1, -1)
    for y in edgeMargin..<(height - edgeMargin) {
        let pixelsA = (baseA + y * rowA).assumingMemoryBound(to: UInt32.self)
        let pixelsB = (baseB + y * rowB).assumingMemoryBound(to: UInt32.self)
        for x in edgeMargin..<(width - edgeMargin) where pixelsA[x] != pixelsB[x] {
            (minX, maxX, minY, maxY) = (min(minX, x), max(maxX, x), min(minY, y), max(maxY, y))
        }
    }
    return maxX < 0 ? "none" : "x\(minX)-\(maxX) y\(minY)-\(maxY)"
}

/// Watches the window's frames for pixel changes. ScreenCaptureKit delivers
/// frames at the full rate even when nothing changed, so a frame counts only
/// when its pixels differ.
final class FrameWaiter: NSObject, SCStreamOutput, @unchecked Sendable {
    private let lock = NSLock()
    private var previous: CVPixelBuffer?
    private var lastChangeAt: UInt64 = 0
    private var reference: CVPixelBuffer?
    private var postedAt: UInt64?
    private var continuation: CheckedContinuation<UInt64?, Never>?
    private var press = 0
    /// The process and frame of the window keys are meant for.
    private let pid: pid_t
    private let frame: CGRect
    /// Whether to record what each press changed in `changed`.
    private let recordChanges: Bool
    /// What the last answered press changed, when recording.
    private(set) var changed = ""
    /// The last answered press's post and first changed frame display times
    /// in mach milliseconds, the clock of Knot's `knot::perf` trace.
    private(set) var times = ""

    init(pid: pid_t, frame: CGRect, recordChanges: Bool) {
        self.pid = pid
        self.frame = frame
        self.recordChanges = recordChanges
    }

    func stream(
        _ stream: SCStream, didOutputSampleBuffer buffer: CMSampleBuffer, of type: SCStreamOutputType
    ) {
        guard type == .screen,
            let pixels = CMSampleBufferGetImageBuffer(buffer),
            let attachments = CMSampleBufferGetSampleAttachmentsArray(buffer, createIfNecessary: false)
                as? [[SCStreamFrameInfo: Any]],
            let info = attachments.first,
            let status = info[.status] as? Int, SCFrameStatus(rawValue: status) == .complete,
            let displayTime = info[.displayTime] as? UInt64
        else { return }
        lock.lock()
        defer { lock.unlock() }
        if let previous, !samePixels(previous, pixels) { lastChangeAt = mach_absolute_time() }
        previous = pixels
        guard let postedAt, displayTime > postedAt, let reference, let continuation,
            !samePixels(reference, pixels)
        else { return }
        if recordChanges {
            changed = changedBounds(reference, pixels)
            times = String(format: "post %.3f frame %.3f", milliseconds(postedAt), milliseconds(displayTime))
        }
        self.postedAt = nil
        self.reference = nil
        self.continuation = nil
        continuation.resume(returning: displayTime - postedAt)
    }

    /// Returns when the window's pixels last changed a random moment in
    /// `quietRange` ago, so the next caret blink toggle is still far off, or
    /// once they have not changed for `staticTime`.
    func waitForQuiet() {
        let start = mach_absolute_time()
        let target = Double.random(in: quietRange)
        while true {
            if milliseconds(mach_absolute_time() - start) > quietLimit * 1000 {
                fail("the window never stayed unchanged for \(quietRange.lowerBound) s; is something animating?")
            }
            let since = lock.withLock { milliseconds(mach_absolute_time() - lastChangeAt) / 1000 }
            if since < target {
                usleep(useconds_t((target - since) * 1_000_000))
            } else if since < target + quietSlack || since >= staticTime {
                return
            } else {
                usleep(1000)
            }
        }
    }

    /// Posts `key` and returns the ticks until the window's pixels change, or
    /// nil when they did not within the timeout. Stops the probe instead when
    /// the window lost key focus, so keys never go to another window.
    func press(_ key: CGKeyCode) async -> UInt64? {
        guard hasKeyFocus(pid: pid, frame: frame) else {
            fail("the window lost key focus; stopped before sending a key")
        }
        return await withCheckedContinuation { continuation in
            lock.lock()
            press += 1
            let current = press
            self.continuation = continuation
            reference = previous
            postedAt = mach_absolute_time()
            lock.unlock()
            CGEvent(keyboardEventSource: nil, virtualKey: key, keyDown: true)?.post(tap: .cghidEventTap)
            CGEvent(keyboardEventSource: nil, virtualKey: key, keyDown: false)?.post(tap: .cghidEventTap)
            DispatchQueue.global().asyncAfter(deadline: .now() + frameTimeout) { [self] in
                lock.lock()
                defer { lock.unlock() }
                guard press == current, let continuation = self.continuation else { return }
                postedAt = nil
                reference = nil
                self.continuation = nil
                continuation.resume(returning: nil)
            }
        }
    }
}

/// Runs one System Events statement and returns its result. NSRunningApplication
/// activation is ignored for a process that is not itself active.
@discardableResult
func runSystemEvents(_ statement: String) -> NSAppleEventDescriptor? {
    var error: NSDictionary?
    let result = NSAppleScript(source: "tell application \"System Events\" to \(statement)")?
        .executeAndReturnError(&error)
    if let error { fail("System Events: \(error)") }
    return result
}

/// Whether keys go to the window at `frame` of process `pid`: it is the
/// focused window of the focused app.
func hasKeyFocus(pid: pid_t, frame: CGRect) -> Bool {
    func attribute(_ element: AXUIElement, _ name: String) -> CFTypeRef? {
        var value: CFTypeRef?
        return AXUIElementCopyAttributeValue(element, name as CFString, &value) == .success ? value : nil
    }
    guard let app = attribute(AXUIElementCreateSystemWide(), kAXFocusedApplicationAttribute) else { return false }
    var focusedPid: pid_t = 0
    AXUIElementGetPid(app as! AXUIElement, &focusedPid)
    guard focusedPid == pid, let window = attribute(app as! AXUIElement, kAXFocusedWindowAttribute),
        let position = attribute(window as! AXUIElement, kAXPositionAttribute),
        let size = attribute(window as! AXUIElement, kAXSizeAttribute)
    else { return false }
    var focusedFrame = CGRect.zero
    AXValueGetValue(position as! AXValue, .cgPoint, &focusedFrame.origin)
    AXValueGetValue(size as! AXValue, .cgSize, &focusedFrame.size)
    return focusedFrame == frame
}

func report(_ name: String, _ samples: [Double]) {
    guard !samples.isEmpty else { return print("\(name): no samples") }
    let sorted = samples.sorted()
    func at(_ fraction: Double) -> Double { sorted[Int(Double(sorted.count - 1) * fraction)] }
    print(
        String(
            format: "%@: n=%d  median %.1f ms  p95 %.1f ms  min %.1f ms  max %.1f ms",
            name, sorted.count, at(0.5), at(0.95), sorted.first!, sorted.last!))
}

setvbuf(stdout, nil, _IONBF, 0)
let verbose = CommandLine.arguments.contains("-v")
let arguments = CommandLine.arguments.filter { $0 != "-v" }
guard arguments.count >= 2 else { fail("usage: perf-latency [-v] <app name or bundle id> [presses] [type|page]") }
let appName = arguments[1]
let presses = arguments.count > 2 ? Int(arguments[2]) ?? 0 : 100
guard presses > 0 else { fail("presses must be a positive number") }
let mode = arguments.count > 3 ? arguments[3] : "type"
guard let keys = ["type": (keyA, keyDelete), "page": (keyPageDown, keyPageUp)][mode] else {
    fail("the keys are `type` or `page`")
}
let names = mode == "type" ? ("type", "delete") : ("page down", "page up")

if !CGPreflightScreenCaptureAccess() {
    CGRequestScreenCaptureAccess()
    fail("grant Screen Recording to this terminal in System Settings, then run again")
}
if !CGPreflightPostEventAccess() {
    CGRequestPostEventAccess()
    fail("grant Accessibility to this terminal in System Settings, then run again")
}

guard
    let app = NSWorkspace.shared.runningApplications.first(where: {
        $0.localizedName == appName || $0.bundleIdentifier == appName
    })
else { fail("no running app named \(appName)") }
let process = "(first process whose unix id is \(app.processIdentifier))"
runSystemEvents("set frontmost of \(process) to true")
runSystemEvents("set position of window 1 of \(process) to {\(windowOrigin.x), \(windowOrigin.y)}")
runSystemEvents("set size of window 1 of \(process) to {\(windowSize.width), \(windowSize.height)}")
try await Task.sleep(for: .milliseconds(500))

let content = try await SCShareableContent.excludingDesktopWindows(true, onScreenWindowsOnly: true)
let placed = CGRect(x: windowOrigin.x, y: windowOrigin.y, width: windowSize.width, height: windowSize.height)
guard
    let window = content.windows.first(where: {
        $0.owningApplication?.processID == app.processIdentifier && $0.windowLayer == 0 && $0.frame == placed
    })
else { fail("\(appName) has no window at \(placed); it may not allow that size") }
guard hasKeyFocus(pid: app.processIdentifier, frame: placed) else { fail("could not give \(appName)'s window key focus") }

/// Types `presses` keys into `window` and returns the latencies of each kind
/// in milliseconds and the number of presses that changed no pixels.
func measure(_ window: SCWindow, presses: Int) async throws -> (forward: [Double], back: [Double], missed: Int) {
    let configuration = SCStreamConfiguration()
    configuration.width = Int(window.frame.width)
    configuration.height = Int(window.frame.height)
    configuration.minimumFrameInterval = CMTime(value: 1, timescale: 120)
    configuration.showsCursor = false
    configuration.pixelFormat = kCVPixelFormatType_32BGRA
    configuration.queueDepth = 6

    let waiter = FrameWaiter(pid: window.owningApplication!.processID, frame: window.frame, recordChanges: verbose)
    let stream = SCStream(
        filter: SCContentFilter(desktopIndependentWindow: window), configuration: configuration, delegate: nil)
    try stream.addStreamOutput(waiter, type: .screen, sampleHandlerQueue: DispatchQueue(label: "frames"))
    try await stream.startCapture()
    try await Task.sleep(for: .milliseconds(300))

    var forward: [Double] = []
    var back: [Double] = []
    var missed = 0
    for index in 0..<(warmupPresses + presses) {
        try await Task.sleep(for: .seconds(settleTime))
        waiter.waitForQuiet()
        let key = index.isMultiple(of: 2) ? keys.0 : keys.1
        let latency = await waiter.press(key)
        if verbose {
            let kind = index < warmupPresses ? "warmup" : key == keys.0 ? names.0 : names.1
            let time = latency.map { String(format: "%.1f ms", milliseconds($0)) } ?? "no change"
            print("\(index + 1) \(kind) \(time) \(latency == nil ? "" : "\(waiter.changed) [\(waiter.times)]")")
        }
        if index >= warmupPresses {
            if let latency {
                if key == keys.0 { forward.append(milliseconds(latency)) } else { back.append(milliseconds(latency)) }
            } else {
                missed += 1
            }
        }
    }
    // Leave the buffer as it was when the count of presses is odd.
    if !(warmupPresses + presses).isMultiple(of: 2) {
        waiter.waitForQuiet()
        _ = await waiter.press(keys.1)
    }
    try await stream.stopCapture()
    return (forward, back, missed)
}

print(
    "\(appName) window \"\(window.title ?? "")\" at \(NSScreen.screens[0].maximumFramesPerSecond) Hz:",
    "\(presses) presses after \(warmupPresses) warmup")
let (forward, back, missed) = try await measure(window, presses: presses)

report(names.0, forward)
report(names.1, back)
report("all", forward + back)
if missed > 0 { print("\(missed) presses changed no pixels within \(frameTimeout) s") }
