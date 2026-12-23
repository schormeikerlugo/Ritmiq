import XCTest
import UIKit
@testable import Ritmiq

final class MotionTests: XCTestCase {
    func testMotionPolicy() {
        for reduced in [true, false] {
            for active in [true, false] {
                for lowPower in [true, false] {
                    let motion = Motion(reduced: reduced, active: active, lowPower: lowPower)
                    XCTAssertEqual(motion.standard() != nil, active && !reduced)
                    XCTAssertEqual(motion.emphasized() != nil, active && !reduced)
                    XCTAssertEqual(motion.loops, active && !reduced && !lowPower)
                    XCTAssertEqual(motion.progressDuration(delta: 0.5, remote: false) != nil, motion.loops)
                }
            }
        }
    }

    func testProgressOnlyInterpolatesRegularPlaybackTicks() {
        let motion = Motion(reduced: false, active: true, lowPower: false)
        XCTAssertEqual(motion.progressDuration(delta: 0.5, remote: false), 0.2)
        XCTAssertEqual(motion.progressDuration(delta: 1, remote: true), 0.2)
        XCTAssertNil(motion.progressDuration(delta: 1, remote: false))
        for delta in [-40.0, -0.5, 0, 5, 30, .infinity, .nan] {
            XCTAssertNil(motion.progressDuration(delta: delta, remote: true))
        }
    }

    @MainActor func testVinylFreezesAndResumesWithoutStackingAnimations() throws {
        let window = UIWindow(frame: CGRect(x: 0, y: 0, width: 40, height: 40))
        let disc = Vinyl.Disc(frame: window.bounds)
        disc.spinning = true
        let layer = try XCTUnwrap(disc.layer.sublayers?.first)
        XCTAssertNil(layer.animation(forKey: "vinyl"))
        window.addSubview(disc)
        disc.spinning = true
        XCTAssertEqual(layer.animationKeys(), ["vinyl"])
        XCTAssertEqual(layer.animation(forKey: "vinyl")?.duration, 16)
        disc.spinning = false
        XCTAssertNil(layer.animation(forKey: "vinyl"))
        let angle = atan2(layer.affineTransform().b, layer.affineTransform().a)
        disc.spinning = true
        let resumed = try XCTUnwrap(layer.animation(forKey: "vinyl") as? CABasicAnimation)
        XCTAssertEqual(try XCTUnwrap(resumed.fromValue as? Double), Double(angle), accuracy: 0.00001)
        disc.removeFromSuperview()
        XCTAssertNil(layer.animation(forKey: "vinyl"))
    }
}
