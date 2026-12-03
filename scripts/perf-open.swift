// Launch-to-content time and memory of an app, measured from outside it so
// every editor is timed the same way.
//
// Usage: perf-open [-v] [-f directory] [-s seconds] [-n runs] [--prepare command] <app> [file] [-- app arguments]
//
// <app> is an app's name, bundle id, or bundle path, or the path of an
// executable (run with this process's environment). Each run runs the
// prepare command with `sh -c`, launches the app with the app arguments
// (opening `file` when given), and waits for its first window.
// ScreenCaptureKit then captures that window; the app has settled once no
// frame has visibly changed a region larger than a blinking caret, outside
// the title and status bars, for `settleTime` (or -s seconds). A run reports when the window appeared, when
// the last such change was displayed (content readable and highlighted), and
// the app's memory then: the `phys_footprint` of its process and all
// descendants, as `footprint` reports it. Then it quits the
// app and waits for it to exit. The first run is a warmup. With -v it prints
// every counted change; with -f <directory> it also saves the first frame
// and the frames after and before each change there, as
// `<run>-<milliseconds since launch>[-first|-before].png`.
//
// Needs Screen Recording for the terminal that runs it. Keep the mouse out
// of the app's windows.

import AppKit
import CoreImage
import CoreMedia
import ScreenCaptureKit

/// How long without a counted change means the app has settled, by default.
nonisolated(unsafe) var settleTime = 3.0
let launchTimeout = 30.0
let settleTimeout = 90.0
/// Changes whose bounding box covers fewer pixels are not counted, so a
/// blinking caret or a spinner never keeps the app from settling.
let minimumChangedArea = 400
/// Pixels whose channels all move by less than this are not counted, so
/// colour-management and compositing shifts that nobody sees are ignored.
let minimumChannelChange = 24
/// Changes entirely within this many pixels of the window's top or bottom
/// are not counted: title and status bars, whose messages are not content.
let barHeight = 40
let edgeMargin = 8

func fail(_ message: String) -> Never {
    FileHandle.standardError.write(Data("perf-open: \(message)\n".utf8))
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

/// Whether two BGRA pixels differ by more than `minimumChannelChange` in a
/// channel.
func visiblyDifferent(_ a: UInt32, _ b: UInt32) -> Bool {
    if a == b { return false }
    for shift in stride(from: 0, to: 24, by: 8) {
        let channelA = Int((a >> UInt32(shift)) & 0xff)
        let channelB = Int((b >> UInt32(shift)) & 0xff)
        if abs(channelA - channelB) > minimumChannelChange { return true }
    }
    return false
}

/// The bounding box of the pixels that visibly differ between two captured
/// BGRA frames, inside the edge margin, or nil when none do.
func changedBounds(_ a: CVPixelBuffer, _ b: CVPixelBuffer) -> CGRect? {
    let width = CVPixelBufferGetWidth(a)
    let height = CVPixelBufferGetHeight(a)
    guard width == CVPixelBufferGetWidth(b), height == CVPixelBufferGetHeight(b) else {
        return CGRect(x: 0, y: 0, width: width, height: height)
    }
    guard width > 2 * edgeMargin, height > 2 * edgeMargin else { return nil }
    CVPixelBufferLockBaseAddress(a, .readOnly)
    CVPixelBufferLockBaseAddress(b, .readOnly)
    defer {
        CVPixelBufferUnlockBaseAddress(a, .readOnly)
        CVPixelBufferUnlockBaseAddress(b, .readOnly)
    }
    guard let baseA = CVPixelBufferGetBaseAddress(a), let baseB = CVPixelBufferGetBaseAddress(b) else {
        return nil
    }
    let rowA = CVPixelBufferGetBytesPerRow(a)
    let rowB = CVPixelBufferGetBytesPerRow(b)
    let offset = edgeMargin * 4
    let length = (width - 2 * edgeMargin) * 4
    var (minX, minY, maxX, maxY) = (width, height, -1, -1)
    for y in edgeMargin..<(height - edgeMargin)
    where memcmp(baseA + y * rowA + offset, baseB + y * rowB + offset, length) != 0 {
        let pixelsA = (baseA + y * rowA).assumingMemoryBound(to: UInt32.self)
        let pixelsB = (baseB + y * rowB).assumingMemoryBound(to: UInt32.self)
        var rowChanged = false
        for x in edgeMargin..<(width - edgeMargin) where visiblyDifferent(pixelsA[x], pixelsB[x]) {
            (minX, maxX) = (min(minX, x), max(maxX, x))
            rowChanged = true
        }
        if rowChanged { (minY, maxY) = (min(minY, y), y) }
    }
    return maxX < 0 ? nil : CGRect(x: minX, y: minY, width: maxX - minX + 1, height: maxY - minY + 1)
}

/// Records when the window's frames last changed a region larger than
/// `minimumChangedArea`.
final class ChangeWatcher: NSObject, SCStreamOutput, @unchecked Sendable {
    private let lock = NSLock()
    private var previous: CVPixelBuffer?
    private let launchedAt: UInt64
    private let verbose: Bool
    private let run: String
    private(set) var lastChangeAt: UInt64

    init(launchedAt: UInt64, startedAt: UInt64, verbose: Bool, run: String) {
        self.launchedAt = launchedAt
        self.run = run
        self.lastChangeAt = startedAt
        self.verbose = verbose
    }

    var lastChange: UInt64 { lock.withLock { lastChangeAt } }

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
        defer { previous = pixels }
        if previous == nil, let framesDirectory {
            let elapsed = milliseconds(displayTime - launchedAt)
            save(pixels, to: framesDirectory.appendingPathComponent(String(format: "%@-%.0f-first.png", run, elapsed)))
        }
        guard let previous, let bounds = changedBounds(previous, pixels),
            Int(bounds.width * bounds.height) >= minimumChangedArea,
            bounds.maxY > CGFloat(barHeight), bounds.minY < CGFloat(CVPixelBufferGetHeight(pixels) - barHeight)
        else { return }
        lastChangeAt = displayTime
        let elapsed = milliseconds(displayTime - launchedAt)
        if verbose { print(String(format: "  change at %.0f ms: %@", elapsed, "\(bounds)")) }
        if let framesDirectory {
            save(previous, to: framesDirectory.appendingPathComponent(String(format: "%@-%.0f-before.png", run, elapsed)))
            save(pixels, to: framesDirectory.appendingPathComponent(String(format: "%@-%.0f.png", run, elapsed)))
        }
    }
}

func save(_ pixels: CVPixelBuffer, to url: URL) {
    let image = CIImage(cvPixelBuffer: pixels)
    guard let cgImage = CIContext().createCGImage(image, from: image.extent),
        let png = NSBitmapImageRep(cgImage: cgImage).representation(using: .png, properties: [:])
    else { return }
    try? png.write(to: url)
}

func runShell(_ command: String) {
    let process = Process()
    process.executableURL = URL(fileURLWithPath: "/bin/sh")
    process.arguments = ["-c", command]
    do { try process.run() } catch { fail("could not run the prepare command: \(error)") }
    process.waitUntilExit()
    if process.terminationStatus != 0 { fail("the prepare command failed") }
}

/// The ids of `pid` and all its descendants.
func processTree(_ pid: pid_t) -> [pid_t] {
    var result = [pid]
    var children = [pid_t](repeating: 0, count: 1024)
    let count = proc_listchildpids(pid, &children, Int32(children.count * MemoryLayout<pid_t>.size))
    for child in children.prefix(Int(max(count, 0))) where child > 0 {
        result += processTree(child)
    }
    return result
}

func physFootprint(_ pid: pid_t) -> UInt64 {
    var usage = rusage_info_v4()
    let result = withUnsafeMutablePointer(to: &usage) {
        $0.withMemoryRebound(to: rusage_info_t?.self, capacity: 1) { proc_pid_rusage(pid, RUSAGE_INFO_V4, $0) }
    }
    return result == 0 ? usage.ri_phys_footprint : 0
}

/// The first on-screen, normal-layer window of `pid` larger than 200×200.
func windowOf(_ pid: pid_t) -> (id: CGWindowID, size: CGSize)? {
    guard let list = CGWindowListCopyWindowInfo([.optionOnScreenOnly, .excludeDesktopElements], kCGNullWindowID)
        as? [[String: Any]]
    else { return nil }
    for info in list {
        guard info[kCGWindowOwnerPID as String] as? pid_t == pid,
            info[kCGWindowLayer as String] as? Int == 0,
            let id = info[kCGWindowNumber as String] as? CGWindowID,
            let boundsInfo = info[kCGWindowBounds as String] as? NSDictionary,
            let bounds = CGRect(dictionaryRepresentation: boundsInfo),
            bounds.width > 200, bounds.height > 200
        else { continue }
        return (id, bounds.size)
    }
    return nil
}

enum Target {
    case bundle(URL)
    case executable(URL)
}

func resolve(_ name: String) -> Target {
    let workspace = NSWorkspace.shared
    if name.hasSuffix(".app") { return .bundle(URL(fileURLWithPath: name)) }
    if let url = workspace.urlForApplication(withBundleIdentifier: name) { return .bundle(url) }
    for directory in ["/Applications", "/System/Applications", NSHomeDirectory() + "/Applications"] {
        let url = URL(fileURLWithPath: "\(directory)/\(name).app")
        if FileManager.default.fileExists(atPath: url.path) { return .bundle(url) }
    }
    if FileManager.default.isExecutableFile(atPath: name) { return .executable(URL(fileURLWithPath: name).absoluteURL.standardizedFileURL) }
    fail("no app or executable named \(name)")
}

/// Launches `target`, opening `file` when given, and returns its process id.
func launch(_ target: Target, file: URL?) async -> pid_t {
    switch target {
    case .bundle(let url):
        let configuration = NSWorkspace.OpenConfiguration()
        configuration.activates = true
        configuration.arguments = appArguments
        do {
            let app =
                if let file {
                    try await NSWorkspace.shared.open([file], withApplicationAt: url, configuration: configuration)
                } else {
                    try await NSWorkspace.shared.openApplication(at: url, configuration: configuration)
                }
            return app.processIdentifier
        } catch {
            fail("could not launch \(url.path): \(error)")
        }
    case .executable(let url):
        let process = Process()
        process.executableURL = url
        process.arguments = appArguments + (file.map { [$0.path] } ?? [])
        process.standardOutput = FileHandle.nullDevice
        process.standardError = FileHandle.nullDevice
        do { try process.run() } catch { fail("could not run \(url.path): \(error)") }
        return process.processIdentifier
    }
}

func isRunning(_ pid: pid_t) -> Bool { kill(pid, 0) == 0 }

func quit(_ pid: pid_t) async {
    let app = NSRunningApplication(processIdentifier: pid)
    if app?.terminate() != true { kill(pid, SIGTERM) }
    for _ in 0..<200 where isRunning(pid) {
        try? await Task.sleep(for: .milliseconds(50))
    }
    if isRunning(pid) {
        print("  did not quit within 10 s; killing it")
        kill(pid, SIGKILL)
        try? await Task.sleep(for: .milliseconds(500))
    }
}

struct Run {
    var window: Double
    var settled: Double
    var memory: Double
}

func measure(_ target: Target, file: URL?, prepare: String?, run: String) async throws -> Run {
    if let prepare { runShell(prepare) }
    let launchedAt = mach_absolute_time()
    let pid = await launch(target, file: file)
    var found: (id: CGWindowID, size: CGSize)?
    while found == nil {
        if milliseconds(mach_absolute_time() - launchedAt) > launchTimeout * 1000 {
            await quit(pid)
            fail("no window appeared within \(launchTimeout) s")
        }
        found = windowOf(pid)
        if found == nil { try await Task.sleep(for: .milliseconds(2)) }
    }
    let windowAt = mach_absolute_time()
    let content = try await SCShareableContent.excludingDesktopWindows(true, onScreenWindowsOnly: true)
    guard let window = content.windows.first(where: { $0.windowID == found!.id }) else {
        await quit(pid)
        fail("ScreenCaptureKit does not list the window")
    }
    if verbose { print("  window \(Int(found!.size.width))×\(Int(found!.size.height))") }
    let configuration = SCStreamConfiguration()
    configuration.width = Int(window.frame.width)
    configuration.height = Int(window.frame.height)
    configuration.minimumFrameInterval = CMTime(value: 1, timescale: 120)
    configuration.showsCursor = false
    configuration.pixelFormat = kCVPixelFormatType_32BGRA
    configuration.queueDepth = 6
    let watcher = ChangeWatcher(launchedAt: launchedAt, startedAt: windowAt, verbose: verbose, run: run)
    let stream = SCStream(
        filter: SCContentFilter(desktopIndependentWindow: window), configuration: configuration, delegate: nil)
    try stream.addStreamOutput(watcher, type: .screen, sampleHandlerQueue: DispatchQueue(label: "frames"))
    try await stream.startCapture()
    while milliseconds(mach_absolute_time() - watcher.lastChange) < settleTime * 1000 {
        if milliseconds(mach_absolute_time() - launchedAt) > settleTimeout * 1000 {
            print("  still changing after \(settleTimeout) s")
            break
        }
        try await Task.sleep(for: .milliseconds(50))
    }
    let memory = processTree(pid).map(physFootprint).reduce(0, +)
    try await stream.stopCapture()
    await quit(pid)
    return Run(
        window: milliseconds(windowAt - launchedAt),
        settled: milliseconds(watcher.lastChange - launchedAt),
        memory: Double(memory) / 1_048_576)
}

func summary(_ name: String, _ values: [Double], _ unit: String, _ format: String) -> String {
    let sorted = values.sorted()
    let median = sorted[(sorted.count - 1) / 2]
    func text(_ value: Double) -> String { String(format: format, value) }
    return "\(name) median \(text(median)) \(unit) (\(text(sorted.first!))–\(text(sorted.last!)))"
}

setvbuf(stdout, nil, _IONBF, 0)
var arguments = Array(CommandLine.arguments.dropFirst())
nonisolated(unsafe) var verbose = false
nonisolated(unsafe) var framesDirectory: URL?
var runs = 5
var prepare: String?
while let first = arguments.first, first.hasPrefix("-") {
    arguments.removeFirst()
    switch first {
    case "-v": verbose = true
    case "-f":
        framesDirectory = arguments.isEmpty ? nil : URL(fileURLWithPath: arguments.removeFirst())
        verbose = true
    case "-s": settleTime = arguments.isEmpty ? 0 : Double(arguments.removeFirst()) ?? 0
    case "-n": runs = arguments.isEmpty ? 0 : Int(arguments.removeFirst()) ?? 0
    case "--prepare": prepare = arguments.isEmpty ? nil : arguments.removeFirst()
    default: fail("unknown option \(first)")
    }
}
let appArguments = arguments.firstIndex(of: "--").map { Array(arguments[($0 + 1)...]) } ?? []
arguments = Array(arguments.prefix { $0 != "--" })
guard (1...2).contains(arguments.count), runs > 0, settleTime > 0 else {
    fail("usage: perf-open [-v] [-f directory] [-s seconds] [-n runs] [--prepare command] <app> [file] [-- app arguments]")
}
if !CGPreflightScreenCaptureAccess() {
    CGRequestScreenCaptureAccess()
    fail("grant Screen Recording to this terminal in System Settings, then run again")
}
let target = resolve(arguments[0])
let file = arguments.count > 1 ? URL(fileURLWithPath: arguments[1]).absoluteURL.standardizedFileURL : nil
if case .bundle(let url) = target,
    NSWorkspace.shared.runningApplications.contains(where: { $0.bundleURL == url })
{
    fail("\(arguments[0]) is already running; quit it first")
}

var results: [Run] = []
for index in 0...runs {
    let run = try await measure(target, file: file, prepare: prepare, run: index == 0 ? "warmup" : "\(index)")
    print(
        String(
            format: "%@ window %.0f ms, settled %.0f ms, %.0f MB",
            index == 0 ? "warmup" : "run \(index)", run.window, run.settled, run.memory))
    if index > 0 { results.append(run) }
    try await Task.sleep(for: .seconds(1))
}
print(summary("window", results.map(\.window), "ms", "%.0f"))
print(summary("settled", results.map(\.settled), "ms", "%.0f"))
print(summary("memory", results.map(\.memory), "MB", "%.0f"))
