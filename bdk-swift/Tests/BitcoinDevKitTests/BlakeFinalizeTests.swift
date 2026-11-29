// The PSBT corpus (blake-korpus/psbt-korpus.json) through Psbt.finalize(), which
// is miniscript's PsbtExt::finalize. This is the Swift test for the miniscript
// patch (path c).
//
// Judged: cases without a final script (1-4 per type). A genuine case must give
// couldFinalize and a transaction byte-identical to tx_hex, and a tampered case
// must give couldFinalize = false. The release-smaller profile has
// panic = "abort", so a panic ends the whole test process. Each case is
// therefore written to stderr before it runs, so the log shows where it stopped.
//
// Not judged: already finalized cases (5-8). miniscript's finalize skips them,
// and bdk-ffi does not expose miniscript's verifying extract. The number of
// such tampered cases that finalize lets through is printed.
//
// Run with: TEST_RUNNER_BLAKE_KORPUS=<path or resource name> xcodebuild test ...

import Foundation
import XCTest
@testable import BitcoinDevKit

final class BlakeFinalizeTests: XCTestCase {
    private func log(_ s: String) {
        FileHandle.standardError.write((s + "\n").data(using: .utf8)!)
    }

    func testFinalizeKorpus() throws {
        let data = try blakeKorpusData()
        let korpus = try JSONSerialization.jsonObject(with: data) as! [String: Any]
        let cases = korpus["cases"] as! [[String: Any]]

        var right = 0, judged = 0, finalizedLetThrough = 0, finalizedRejectTotal = 0
        for c in cases {
            let id = c["id"] as! String
            let accept = (c["expect"] as! String) == "accept"
            let n = Int(id.split(separator: "-").last!)!
            let psbt = try Psbt(psbtBase64: c["psbt"] as! String)
            log("prövar \(id)")
            let r = psbt.finalize()
            if n >= 5 {
                if !accept {
                    finalizedRejectTotal += 1
                    if r.couldFinalize { finalizedLetThrough += 1 }
                }
                log("     \(id) redan finaliserad, bedöms inte · couldFinalize \(r.couldFinalize)")
                continue
            }
            judged += 1
            var ok = false
            var text: String
            if r.couldFinalize {
                let hex = try r.psbt.extractTx().serialize().map { String(format: "%02x", $0) }.joined()
                let same = hex == (c["tx_hex"] as? String)
                ok = accept && same
                text = same ? "finaliserad, tx identisk" : "finaliserad, tx AVVIKER"
            } else {
                ok = !accept
                text = "avvisad: \(r.errors.map { "\($0)" } ?? "")"
            }
            if ok { right += 1 }
            log("\(ok ? "grön" : "RÖD ") \(id) väntat \(accept ? "accept" : "reject") · \(text)")
        }
        log("\(right) av \(judged) bedömda gröna · finalize släpper igenom \(finalizedLetThrough) av \(finalizedRejectTotal) redan finaliserade manipulerade")
        XCTAssertEqual(right, judged)
        XCTAssertEqual(judged, 16)
    }
}
