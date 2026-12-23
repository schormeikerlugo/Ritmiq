import ImageIO
import UIKit

// Keep list thumbnails separate from the large player artwork. Share the
// decoded cover with Control Center and coalesce concurrent requests.
actor Artwork {
    static let shared = Artwork()
    private let images = NSCache<NSString, UIImage>()
    private let session: URLSession
    private var pending: [String: Task<UIImage?, Never>] = [:]

    private init() {
        images.totalCostLimit = 32 * 1024 * 1024
        let config = URLSessionConfiguration.default
        config.urlCache = URLCache(memoryCapacity: 8 * 1024 * 1024, diskCapacity: 120 * 1024 * 1024,
                                   diskPath: "ritmiq-covers")
        config.requestCachePolicy = .returnCacheDataElseLoad
        config.httpMaximumConnectionsPerHost = 4
        config.timeoutIntervalForRequest = 15
        session = URLSession(configuration: config)
    }

    func image(_ value: String?, pixels: Int) async -> UIImage? {
        guard let value, let url = URL(string: value), url.scheme == "https" else { return nil }
        let key = "\(pixels):\(value)"
        if let result = images.object(forKey: key as NSString) { return result }
        if let task = pending[key] { return await task.value }
        let task = Task<UIImage?, Never> { [session] in
            guard let (data, response) = try? await session.data(from: url),
                  (response as? HTTPURLResponse)?.statusCode == 200,
                  let source = CGImageSourceCreateWithData(data as CFData, nil) else { return nil }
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
