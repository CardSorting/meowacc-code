// [LAYER: UI]
import AppKit
import Foundation

/// Guarded local FFmpeg screen recording and screenshot capture helpers for the Window Overlay.
extension OverlayCoordinator {
    func toggleFfmpegRecording(start: Bool) {
        if start {
            if let app = state.latestScene?.appName, app.contains("[Privacy Shielded]") {
                state.setRecordingScreen(false)
                return
            }
            let metrics = DisplayTopology.primaryLogicalMetrics()
            let capW = min(1280, max(320, Int(metrics.size.width.rounded())))
            let capH = min(800, max(200, Int(metrics.size.height.rounded())))
            runtime.request("media.recordStart", params: [
                "fps": 2,
                "width": capW,
                "height": capH,
                "maxDurationSecs": 300
            ]) { [weak self] res in
                guard let self else { return }
                switch res {
                case .success(let payload):
                    let sid = payload["sessionId"] as? String ?? "rec_\(Int(Date().timeIntervalSince1970))"
                    self.state.setRecordingScreen(true, sessionId: sid)
                case .failure:
                    self.state.setRecordingScreen(false)
                }
            }
        } else {
            runtime.request("media.recordStop", params: [:]) { [weak self] _ in
                self?.state.setRecordingScreen(false)
            }
        }
    }

    func captureFfmpegScreenshot() {
        if let app = state.latestScene?.appName, app.contains("[Privacy Shielded]") {
            state.recordAudit(category: "shield", message: "Blocked FFmpeg screenshot while Privacy Shielded app is active (\(app))")
            state.appendTranscript(isUser: false, text: "Blocked FFmpeg screenshot because a Privacy Shielded app (\(app)) is currently in focus.")
            return
        }
        let metrics = DisplayTopology.primaryLogicalMetrics()
        runtime.request("media.screenshot", params: [
            "width": Int(metrics.size.width.rounded()),
            "height": Int(metrics.size.height.rounded()),
            "quality": 5
        ]) { [weak self] res in
            if case .success(let payload) = res,
               let dataUrl = payload["screenshotDataUrl"] as? String,
               let comma = dataUrl.firstIndex(of: ","),
               let data = Data(base64Encoded: String(dataUrl[dataUrl.index(after: comma)...])),
               let img = NSImage(data: data) {
                self?.state.setLatestScreenshot(img)
                self?.state.recordAudit(category: "desktop", message: "FFmpeg screenshot archived (\(payload["objectKey"] as? String ?? ""))")
                self?.refreshStorageStatus()
            }
        }
    }
}
