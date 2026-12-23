import ImageIO
import UIKit
import SwiftUI

// Keep list thumbnails separate from the large player artwork. Share the
// decoded cover with Control Center and coalesce concurrent requests.
actor Artwork {
    static let shared = Artwork()
    private let images = NSCache<NSString, UIImage>()
    private let colors = NSCache<NSString, Palette>()
    final class Palette: Sendable {
        let main: Color
        let secondary: Color
        init(_ main: Color, _ secondary: Color) {
            self.main = main
            self.secondary = secondary
        }
    }
    private let session: URLSession
    private var pending: [String: Task<UIImage?, Never>] = [:]
    var diskUsage: Int64 { Int64(session.configuration.urlCache?.currentDiskUsage ?? 0) }
    func clearCache() {
        images.removeAllObjects()
        colors.removeAllObjects()
        session.configuration.urlCache?.removeAllCachedResponses()
    }

    // Same 24x24 saturation-weighted sample as lib/dominant-color.js.
    func dominant(_ url: String?) async -> Color? {
        await palette(url)?.main
    }

    func palette(_ url: String?) async -> Palette? {
        guard let url else { return nil }
        if let cached = colors.object(forKey: url as NSString) { return cached }
        guard let image = await image(url, pixels: 420)?.cgImage else { return nil }
        var bytes = [UInt8](repeating: 0, count: 24 * 24 * 4)
        let rendered = bytes.withUnsafeMutableBytes { raw -> Bool in
            guard let context = CGContext(data: raw.baseAddress, width: 24, height: 24, bitsPerComponent: 8,
                bytesPerRow: 96, space: CGColorSpaceCreateDeviceRGB(),
                bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue) else { return false }
            context.draw(image, in: CGRect(x: 0, y: 0, width: 24, height: 24))
            return true
        }
        guard rendered else { return nil }
        var sum = SIMD3<Double>.zero
        var regions = [SIMD3<Double>](repeating: .zero, count: 9)
        var weights = [Double](repeating: 0, count: 9)
        var total = 0.0
        for i in stride(from: 0, to: bytes.count, by: 4) where bytes[i+3] >= 128 {
            let rgb = SIMD3(Double(bytes[i]), Double(bytes[i+1]), Double(bytes[i+2])) / Double(bytes[i+3])
            let lum = rgb.x * 0.299 + rgb.y * 0.587 + rgb.z * 0.114
            guard (0.1...0.95).contains(lum) else { continue }
            let weight = 0.3 + (rgb.max() - rgb.min()) / rgb.max()
            sum += rgb * weight
            total += weight
            let region = i / (4 * 24 * 8) * 3 + (i / 4 % 24) / 8
            regions[region] += rgb * weight
            weights[region] += weight
        }
        guard total > 0 else { return nil }
        let value = sum * (0.7 / total)
        let candidates = regions.indices.filter { weights[$0] > 3 }.map { regions[$0] * (0.7 / weights[$0]) }
        let other = candidates.max { absDistance($0, value) < absDistance($1, value) } ?? value
        let pair = Palette(Color(red: value.x, green: value.y, blue: value.z),
                           Color(red: other.x, green: other.y, blue: other.z))
        colors.setObject(pair, forKey: url as NSString)
        return pair
    }

    private func absDistance(_ a: SIMD3<Double>, _ b: SIMD3<Double>) -> Double {
        let d = a - b
        return (d * d).sum()
    }

    private init() {
        images.totalCostLimit = 32 * 1024 * 1024
        colors.countLimit = 128
        let config = URLSessionConfiguration.default
        config.urlCache = URLCache(memoryCapacity: 8 * 1024 * 1024, diskCapacity: 120 * 1024 * 1024,
                                   diskPath: "ritmiq-covers")
        config.requestCachePolicy = .returnCacheDataElseLoad
        config.httpMaximumConnectionsPerHost = 4
        config.timeoutIntervalForRequest = 15
        session = URLSession(configuration: config)
    }

    func image(_ value: String?, pixels: Int) async -> UIImage? {
        #if targetEnvironment(simulator)
        if let value, value.hasPrefix("ritmiq-test:cover"), ProcessInfo.processInfo.arguments.contains("-ritmiq-karaoke-test") {
            return UIGraphicsImageRenderer(size: CGSize(width: 96, height: 96)).image { context in
                (value.hasSuffix("1") ? UIColor.systemIndigo : UIColor.systemPink).setFill()
                context.fill(CGRect(x: 0, y: 0, width: 96, height: 96))
                UIColor.systemTeal.setFill()
                context.fill(CGRect(x: 0, y: 64, width: 96, height: 32))
            }
        }
        #endif
        guard !Task.isCancelled, let value, let url = URL(string: value), url.scheme == "https" else { return nil }
        let key = "\(pixels):\(value)"
        if let result = images.object(forKey: key as NSString) { return result }
        if let task = pending[key] { return await task.value }
        let task = Task<UIImage?, Never> { [session] in
            guard let (data, response) = try? await session.data(from: url),
                  (response as? HTTPURLResponse)?.statusCode == 200,
                  let source = CGImageSourceCreateWithData(data as CFData, [kCGImageSourceShouldCache: false] as CFDictionary) else { return nil }
            let options: [CFString: Any] = [
                kCGImageSourceCreateThumbnailFromImageAlways: true,
                kCGImageSourceCreateThumbnailWithTransform: true,
                kCGImageSourceThumbnailMaxPixelSize: pixels,
                kCGImageSourceShouldCacheImmediately: true
            ]
            guard let small = CGImageSourceCreateThumbnailAtIndex(source, 0, options as CFDictionary) else { return nil }
            return UIImage(cgImage: small)
        }
        pending[key] = task
        let result = await task.value
        pending[key] = nil
        if let result, let cg = result.cgImage {
            images.setObject(result, forKey: key as NSString, cost: cg.bytesPerRow * cg.height)
        }
        return result
    }
}
