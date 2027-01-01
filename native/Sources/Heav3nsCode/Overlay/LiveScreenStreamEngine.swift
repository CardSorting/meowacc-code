// [LAYER: INFRASTRUCTURE]
import AppKit
import CoreGraphics
import CoreMedia
import CoreVideo
import Foundation
import ImageIO
@preconcurrency import ScreenCaptureKit
import UniformTypeIdentifiers

/// Continuous low-latency macOS screen feed powered by `ScreenCaptureKit` (`SCStream`).
/// Excludes `HEAV3NS-OVER` by process ID, scales directly to 1x logical display coordinates,
/// caches the freshest JPEG frame for 0ms hot reads by `MacOSDesktopDriver`, and applies a
/// pixel-delta stillness gate so unchanged screens consume zero re-encoding CPU or API tokens.
final class LiveScreenStreamEngine: NSObject, SCStreamOutput, SCStreamDelegate, @unchecked Sendable {
    var onFrameUpdated: ((CapturedScreenFrame) -> Void)?
    var onStreamStateChanged: ((Bool, Int) -> Void)?

    private(set) var isStreaming: Bool = false
    private(set) var targetFps: Int = 2
    private(set) var skippedStillFrames: UInt64 = 0
    private(set) var encodedFrames: UInt64 = 0

    private static let srgbColorSpace = CGColorSpace(name: CGColorSpace.sRGB)
    private static let jpegEncodeProps: CFDictionary = [
        kCGImageDestinationLossyCompressionQuality: 0.74
    ] as CFDictionary
    private let frameLock = NSLock()
    private var cachedFrame: CapturedScreenFrame?
    private var cachedFrameTimestamp: CFAbsoluteTime = 0
    private var cachedBackingScale: CGFloat = 1.0
    private var lastSignature: UInt64 = 0
    private var streamGeneration: UInt64 = 0
    private var isStarting: Bool = false

    private var stream: SCStream?
    private let sampleQueue = DispatchQueue(label: "io.heav3ns.over.screen.stream", qos: .userInteractive)
    let privacyShield: PrivacyShieldStore

    init(privacyShield: PrivacyShieldStore = PrivacyShieldStore()) {
        self.privacyShield = privacyShield
        super.init()
    }

    deinit { dispose() }

    /// Invalidates the cached hot frame after a mutating desktop action so post-action
    /// observations are guaranteed to capture fresh post-action pixels.
    func invalidateHotFrame() {
        frameLock.lock()
        cachedFrame = nil
        cachedFrameTimestamp = 0
        lastSignature = 0
        frameLock.unlock()
    }

    /// Returns the most recent cached frame if younger than `maxAgeSeconds` (default 1.5s) for 0ms reads.
    func latestHotFrame(maxAgeSeconds: TimeInterval = 1.5) -> CapturedScreenFrame? {
        frameLock.lock()
        defer { frameLock.unlock() }
        guard let frame = cachedFrame,
              CFAbsoluteTimeGetCurrent() - cachedFrameTimestamp <= maxAgeSeconds else {
            return nil
        }
        return frame
    }

    func updateTargetFps(_ fps: Int) {
        let clamped = max(1, min(4, fps))
        guard clamped != targetFps else { return }
        targetFps = clamped
        if isStreaming {
            stop()
            start(fps: clamped)
        }
    }

    func start(fps: Int? = nil) {
        if let fps { targetFps = max(1, min(4, fps)) }
        guard !isStreaming, !isStarting, NSClassFromString("XCTestCase") == nil else { return }
        guard CGPreflightScreenCaptureAccess() else { return }

        isStarting = true
        let mainScale = Thread.isMainThread ? (NSScreen.main?.backingScaleFactor ?? 1.0) : 1.0
        frameLock.lock()
        cachedBackingScale = mainScale
        streamGeneration &+= 1
        let myGeneration = streamGeneration
        frameLock.unlock()

        let desiredFps = targetFps
        let selfPid = ProcessInfo.processInfo.processIdentifier
        let metrics = DisplayTopology.primaryLogicalMetrics()
        let targetW = max(1, Int(metrics.size.width.rounded()))
        let targetH = max(1, Int(metrics.size.height.rounded()))

        Task.detached(priority: .userInitiated) { [weak self] in
            guard let self else { return }
            do {
                let content = try await SCShareableContent.excludingDesktopWindows(false, onScreenWindowsOnly: true)
                let mainDisplayId = CGMainDisplayID()
                guard let display = content.displays.first(where: { $0.displayID == mainDisplayId }) ?? content.displays.first else {
                    DispatchQueue.main.async { self.isStarting = false }
                    return
                }
                let excludedApps = content.applications.filter { app in
                    app.processID == selfPid || self.privacyShield.shouldExclude(appName: app.applicationName, bundleIdentifier: app.bundleIdentifier)
                }
                let filter = SCContentFilter(display: display, excludingApplications: excludedApps, exceptingWindows: [])
                let config = SCStreamConfiguration()
                config.width = targetW
                config.height = targetH
                config.minimumFrameInterval = CMTime(value: 1, timescale: CMTimeScale(desiredFps))
                config.pixelFormat = kCVPixelFormatType_32BGRA
                config.showsCursor = true
                config.scalesToFit = true
                config.queueDepth = 2

                let scStream = SCStream(filter: filter, configuration: config, delegate: self)
                try scStream.addStreamOutput(self, type: .screen, sampleHandlerQueue: self.sampleQueue)
                try await scStream.startCapture()

                let stillCurrent: Bool = {
                    self.frameLock.lock()
                    defer { self.frameLock.unlock() }
                    return self.streamGeneration == myGeneration
                }()
                guard stillCurrent else {
                    try? await scStream.stopCapture()
                    return
                }

                DispatchQueue.main.async {
                    self.isStarting = false
                    self.stream = scStream
                    self.isStreaming = true
                    self.onStreamStateChanged?(true, desiredFps)
                }
            } catch {
                DispatchQueue.main.async {
                    self.isStarting = false
                    self.isStreaming = false
                    self.onStreamStateChanged?(false, desiredFps)
                }
            }
        }
    }

    func stop() {
        frameLock.lock()
        streamGeneration &+= 1
        cachedFrame = nil
        cachedFrameTimestamp = 0
        lastSignature = 0
        frameLock.unlock()
        isStarting = false
        let active = stream
        stream = nil
        isStreaming = false
        onStreamStateChanged?(false, targetFps)
        if let active {
            Task.detached { try? await active.stopCapture() }
        }
    }

    /// Pure deterministic stillness gate (exposed for unit tests): returns `true` if frame changed.
    /// When the live stream confirms the screen is still unchanged, refreshes `cachedFrameTimestamp`
    /// so 0ms hot reads remain fresh without burning CPU on redundant JPEG encoding.
    func shouldEncodeFrame(signature: UInt64) -> Bool {
        frameLock.lock()
        defer { frameLock.unlock() }
        if lastSignature != 0 && lastSignature == signature {
            skippedStillFrames += 1
            if cachedFrame != nil {
                cachedFrameTimestamp = CFAbsoluteTimeGetCurrent()
            }
            return false
        }
        lastSignature = signature
        encodedFrames += 1
        return true
    }

    // MARK: - SCStreamOutput

    func stream(_ stream: SCStream, didOutputSampleBuffer sampleBuffer: CMSampleBuffer, of type: SCStreamOutputType) {
        guard type == .screen, sampleBuffer.isValid,
              let pixelBuffer = CMSampleBufferGetImageBuffer(sampleBuffer) else {
            return
        }
        CVPixelBufferLockBaseAddress(pixelBuffer, .readOnly)
        defer { CVPixelBufferUnlockBaseAddress(pixelBuffer, .readOnly) }

        let width = CVPixelBufferGetWidth(pixelBuffer)
        let height = CVPixelBufferGetHeight(pixelBuffer)
        let bytesPerRow = CVPixelBufferGetBytesPerRow(pixelBuffer)
        guard width > 0, height > 0, let base = CVPixelBufferGetBaseAddress(pixelBuffer) else { return }

        // Fast 64-point perceptual FNV-1a signature to skip JPEG encoding during screen stillness
        let sig = Self.computeSampleSignature(base: base, width: width, height: height, bytesPerRow: bytesPerRow)
        guard shouldEncodeFrame(signature: sig) else { return }

        let encoded: CapturedScreenFrame? = autoreleasepool {
            guard let colorSpace = Self.srgbColorSpace,
                  let ctx = CGContext(
                    data: base,
                    width: width,
                    height: height,
                    bitsPerComponent: 8,
                    bytesPerRow: bytesPerRow,
                    space: colorSpace,
                    bitmapInfo: CGBitmapInfo.byteOrder32Little.rawValue | CGImageAlphaInfo.premultipliedFirst.rawValue
                  ),
                  let cgImage = ctx.makeImage() else {
                return nil
            }

            // Encode directly via ImageIO `CGImageDestination` without materializing an
            // extra ~5.2 MB uncompressed `NSBitmapImageRep` AppKit bitmap copy per frame.
            let jpegMutable = NSMutableData(capacity: 96 * 1024) ?? NSMutableData()
            guard let dest = CGImageDestinationCreateWithData(
                jpegMutable as CFMutableData,
                UTType.jpeg.identifier as CFString,
                1,
                nil
            ) else {
                return nil
            }
            CGImageDestinationAddImage(dest, cgImage, Self.jpegEncodeProps)
            guard CGImageDestinationFinalize(dest),
                  jpegMutable.length > 0,
                  jpegMutable.length <= 1_400_000 else {
                return nil
            }
            let jpegData = jpegMutable as Data

            let preview = NSImage(cgImage: cgImage, size: NSSize(width: width, height: height))
            frameLock.lock()
            let scale = cachedBackingScale
            frameLock.unlock()
            return CapturedScreenFrame(
                dataUrl: "data:image/jpeg;base64,\(jpegData.base64EncodedString())",
                width: width,
                height: height,
                backingScaleFactor: scale,
                previewImage: preview
            )
        }
        guard let frame = encoded else { return }
        frameLock.lock()
        cachedFrame = frame
        cachedFrameTimestamp = CFAbsoluteTimeGetCurrent()
        frameLock.unlock()

        DispatchQueue.main.async { [weak self] in
            self?.onFrameUpdated?(frame)
        }
    }

    func stream(_ stream: SCStream, didStopWithError error: Error) {
        DispatchQueue.main.async { [weak self] in
            guard let self else { return }
            self.isStreaming = false
            self.stream = nil
            self.onStreamStateChanged?(false, self.targetFps)
        }
    }

    static func computeSampleSignature(base: UnsafeMutableRawPointer, width: Int, height: Int, bytesPerRow: Int) -> UInt64 {
        let ptr = base.assumingMemoryBound(to: UInt8.self)
        let totalBytes = height * bytesPerRow
        var hash: UInt64 = 14695981039346656037
        let cols = 8
        let rows = 8
        for r in 0..<rows {
            let y = (r * height) / rows
            for c in 0..<cols {
                let x = (c * width) / cols
                let offset = y * bytesPerRow + x * 4
                guard offset + 2 < totalBytes else { continue }
                for ch in 0..<3 {
                    hash ^= UInt64(ptr[offset + ch])
                    hash &*= 1099511628211
                }
            }
        }
        return hash
    }

    func dispose() {
        stop()
        onFrameUpdated = nil
        onStreamStateChanged = nil
    }
}
