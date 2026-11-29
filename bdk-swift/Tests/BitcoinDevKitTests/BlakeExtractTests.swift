// The PSBT corpus (blake-korpus/psbt-korpus.json) through Psbt.finalize() followed
// by Psbt.extractTxVerified(), the recipe the app is meant to use. Unlike
// BlakeFinalizeTests, every case is judged, including already finalized ones
// (5-8 per type), because extractTxVerified runs miniscript's interpreter on
// every input.
//
// A case is accepted when finalize gives couldFinalize and extractTxVerified
// succeeds. It is green when that matches the corpus's expect and, for accepted
// cases, only when the transaction is byte-identical to tx_hex. Each case is
// written to stderr before it runs, since a panic aborts the test process.
//
// Run with: TEST_RUNNER_BLAKE_KORPUS=<path or resource name> xcodebuild test ...

import Foundation
import XCTest
@testable import BitcoinDevKit

final class BlakeExtractTests: XCTestCase {
    private func log(_ s: String) {
        FileHandle.standardError.write((s + "\n").data(using: .utf8)!)
    }

    func testFinalizeThenVerifiedExtract() throws {
        let data = try blakeKorpusData()
        let korpus = try JSONSerialization.jsonObject(with: data) as! [String: Any]
        let cases = korpus["cases"] as! [[String: Any]]

        var right = 0
        for c in cases {
            let id = c["id"] as! String
            let accept = (c["expect"] as! String) == "accept"
            let psbt = try Psbt(psbtBase64: c["psbt"] as! String)
            log("prövar \(id)")
            var ok: Bool
            var text: String
            let r = psbt.finalize()
            if !r.couldFinalize {
                ok = !accept
                text = "avvisad i finalize: \(r.errors.map { "\($0)" } ?? "")"
            } else {
                do {
                    let hex = try r.psbt.extractTxVerified().serialize()
                        .map { String(format: "%02x", $0) }.joined()
                    let same = hex == (c["tx_hex"] as? String)
                    ok = accept && same
                    text = same ? "godtagen, tx identisk" : "godtagen, tx AVVIKER"
                } catch {
                    ok = !accept
                    text = "avvisad i extractTxVerified: \(error)"
                }
            }
            if ok { right += 1 }
            log("\(ok ? "grön" : "RÖD ") \(id) väntat \(accept ? "accept" : "reject") · \(text)")
        }
        log("\(right) av \(cases.count) gröna")
        XCTAssertEqual(right, cases.count)
        XCTAssertEqual(cases.count, 32)
    }
}
