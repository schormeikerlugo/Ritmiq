import ImageIO
import UIKit
import SwiftUI

// Keep list thumbnails separate from the large player artwork. Share the
// decoded cover with Control Center and coalesce concurrent requests.
actor Artwork {
    static let shared = Artwork()
    private let images = NSCache<NSString, UIImage>()
    private let colors = NSCache<NSString, UIColor>()
    private let session: URLSession
    private var pending: [String: Task<UIImage?, Never>] = [:]

    // Same 24x24 saturation-weighted sample as lib/dominant-color.js.
    func dominant(_ url: String?) async -> Color? {
        guard let url else { return nil }
        if let cached = colors.object(forKey: url as NSString) { return Color(uiColor: cached) }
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
        var total = 0.0
        for i in stride(from: 0, to: bytes.count, by: 4) where bytes[i+3] >= 128 {
            let rgb = SIMD3(Double(bytes[i]), Double(bytes[i+1]), Double(bytes[i+2])) / Double(bytes[i+3])
            let lum = rgb.x * 0.299 + rgb.y * 0.587 + rgb.z * 0.114
            guard (0.1...0.95).contains(lum) else { continue }
            let weight = 0.3 + (rgb.max() - rgb.min()) / rgb.max()
            sum += rgb * weight
            total += weight
        }
        guard total > 0 else { return nil }
        let value = sum * (0.7 / total)
        let color = UIColor(red: value.x, green: value.y, blue: value.z, alpha: 1)
        colors.setObject(color, forKey: url as NSString)
        return Color(uiColor: color)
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
