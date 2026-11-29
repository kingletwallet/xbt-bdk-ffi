// Loads the corpus named by BLAKE_KORPUS (set with TEST_RUNNER_BLAKE_KORPUS). The value is
// either a file path on the Mac or the name of a JSON resource in the test bundle
// (psbt-korpus or psbt-korpus-red), which is how the corpus reaches a physical device.

import Foundation
import XCTest

func blakeKorpusData() throws -> Data {
    guard let value = ProcessInfo.processInfo.environment["BLAKE_KORPUS"] else {
        throw XCTSkip("BLAKE_KORPUS är inte satt")
    }
    if FileManager.default.fileExists(atPath: value) {
        return try Data(contentsOf: URL(fileURLWithPath: value))
    }
    guard let url = Bundle.module.url(forResource: value, withExtension: "json") else {
        throw NSError(domain: "korpus", code: 1,
                      userInfo: [NSLocalizedDescriptionKey: "hittar varken fil eller resurs: \(value)"])
    }
    return try Data(contentsOf: url)
}
