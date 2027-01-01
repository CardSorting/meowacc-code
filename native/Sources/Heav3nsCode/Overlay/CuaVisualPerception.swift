// [LAYER: INFRASTRUCTURE]
import AppKit
import CoreGraphics
import Foundation

/// Pure-Swift CoreGraphics connected-component + IoU Non-Maximum Suppression (NMS) visual
/// Set-of-Marks fallback detector for Canvas, WebGL, Remote Desktop, and zero-AX macOS windows.
/// Mirrors Rust `src/plumbing/cua_perception.rs` identically with zero external dependencies.
enum CuaVisualPerception {
    private static let srgbColorSpace = CGColorSpace(name: CGColorSpace.sRGB)

    struct VisualCandidate {
        let bounds: CGRect
        let confidence: Double
        let isTextLike: Bool
    }

    static func iou(_ a: CGRect, _ b: CGRect) -> Double {
        let inter = a.intersection(b)
        guard !inter.isNull, inter.width > 0, inter.height > 0 else { return 0.0 }
        let interArea = Double(inter.width * inter.height)
        let unionArea = max(1e-6, Double(a.width * a.height) + Double(b.width * b.height) - interArea)
        return interArea / unionArea
    }

    /// Detects high-contrast UI boxes directly from a raw RGBA8 pixel buffer (used by unit tests and `detectElements(in:)`).
    static func detectElements(
        rgba: [UInt8],
        width: Int,
        height: Int,
        minConfidence: Double = 0.50,
        maxRegions: Int = 48
    ) -> [ObservedUIElement] {
        guard width > 0, height > 0, width <= 8192, height <= 8192,
              rgba.count >= width * height * 4 else {
            return []
        }

        let cell = 8
        let gw = (width + cell - 1) / cell
        let gh = (height + cell - 1) / cell
        var active = [Bool](repeating: false, count: gw * gh)

        rgba.withUnsafeBufferPointer { buf in
            guard let ptr = buf.baseAddress else { return }
            let rowStride = width * 4
            for gy in 0..<gh {
                let y0 = gy * cell
                let y1 = min(y0 + cell, height)
                for gx in 0..<gw {
                    let x0 = gx * cell
                    let x1 = min(x0 + cell, width)
                    var minL: UInt8 = 255
                    var maxL: UInt8 = 0
                    var hit = false
                    var py = y0
                    while py < y1 && !hit {
                        let rowBase = py * rowStride
                        var px = x0
                        while px < x1 {
                            let i = rowBase + px * 4
                            let r = UInt32(ptr[i]) &* 77
                            let g = UInt32(ptr[i + 1]) &* 150
                            let b = UInt32(ptr[i + 2]) &* 29
                            let luma = UInt8((r &+ g &+ b) >> 8)
                            if luma < minL { minL = luma }
                            if luma > maxL { maxL = luma }
                            if Int(maxL) - Int(minL) >= 24 {
                                hit = true
                                break
                            }
                            px += 1
                        }
                        py += 1
                    }
                    if hit {
                        active[gy * gw + gx] = true
                    }
                }
            }
        }

        var visited = [Bool](repeating: false, count: gw * gh)
        var candidates = [VisualCandidate]()
        var stack = [(Int, Int)]()
        stack.reserveCapacity(64)

        for sy in 0..<gh {
            for sx in 0..<gw {
                let idx = sy * gw + sx
                if !active[idx] || visited[idx] { continue }
                visited[idx] = true
                stack.removeAll(keepingCapacity: true)
                stack.append((sx, sy))
                var minX = sx, minY = sy, maxX = sx, maxY = sy
                var cells = 0

                while let (cx, cy) = stack.popLast() {
                    cells += 1
                    if cx < minX { minX = cx }
                    if cy < minY { minY = cy }
                    if cx > maxX { maxX = cx }
                    if cy > maxY { maxY = cy }
                    if cx > 0 {
                        let nidx = cy * gw + (cx - 1)
                        if active[nidx] && !visited[nidx] { visited[nidx] = true; stack.append((cx - 1, cy)) }
                    }
                    if cx + 1 < gw {
                        let nidx = cy * gw + (cx + 1)
                        if active[nidx] && !visited[nidx] { visited[nidx] = true; stack.append((cx + 1, cy)) }
                    }
                    if cy > 0 {
                        let nidx = (cy - 1) * gw + cx
                        if active[nidx] && !visited[nidx] { visited[nidx] = true; stack.append((cx, cy - 1)) }
                    }
                    if cy + 1 < gh {
                        let nidx = (cy + 1) * gw + cx
                        if active[nidx] && !visited[nidx] { visited[nidx] = true; stack.append((cx, cy + 1)) }
                    }
                }

                let bx = CGFloat(minX * cell)
                let by = CGFloat(minY * cell)
                let bw = CGFloat(min((maxX - minX + 1) * cell, width - minX * cell))
                let bh = CGFloat(min((maxY - minY + 1) * cell, height - minY * cell))
                if bw >= 12, bh >= 12 {
                    let areaCells = max(1, (maxX - minX + 1) * (maxY - minY + 1))
                    let fillRatio = Double(cells) / Double(areaCells)
                    let conf = min(0.99, 0.55 + 0.40 * fillRatio)
                    if conf >= minConfidence {
                        candidates.append(VisualCandidate(
                            bounds: CGRect(x: bx, y: by, width: bw, height: bh),
                            confidence: conf,
                            isTextLike: (bw / bh) > 2.2
                        ))
                    }
                }
            }
        }

        // IoU Non-Maximum Suppression
        candidates.sort { $0.confidence > $1.confidence }
        var kept = [VisualCandidate]()
        for cand in candidates {
            if !kept.contains(where: { iou($0.bounds, cand.bounds) > 0.5 }) {
                kept.append(cand)
                if kept.count >= max(1, maxRegions) { break }
            }
        }

        return kept.enumerated().map { idx, item in
            let som = idx + 1
            return ObservedUIElement(
                id: "vis-\(som)",
                somId: som,
                role: item.isTextLike ? "AXVisualText" : "AXVisualControl",
                label: item.isTextLike ? "Visual Text #\(som)" : "Visual Control #\(som)",
                value: "",
                bounds: item.bounds,
                enabled: true,
                focused: false,
                isSecureField: false
            )
        }
    }

    /// Renders a `CGImage` into a compact RGBA8 buffer and detects visual Set-of-Marks regions.
    static func detectElements(in cgImage: CGImage, maxRegions: Int = 48) -> [ObservedUIElement] {
        let w = cgImage.width
        let h = cgImage.height
        guard w > 0, h > 0, w <= 4096, h <= 4096 else { return [] }
        return autoreleasepool {
            var rgba = [UInt8](repeating: 0, count: w * h * 4)
            guard let colorSpace = srgbColorSpace,
                  let ctx = CGContext(
                    data: &rgba,
                    width: w,
                    height: h,
                    bitsPerComponent: 8,
                    bytesPerRow: w * 4,
                    space: colorSpace,
                    bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue | CGBitmapInfo.byteOrder32Big.rawValue
                  ) else {
                return []
            }
            ctx.draw(cgImage, in: CGRect(x: 0, y: 0, width: w, height: h))
            return detectElements(rgba: rgba, width: w, height: h, maxRegions: maxRegions)
        }
    }
}
