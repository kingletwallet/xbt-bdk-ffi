// The PSBT corpus (blake-korpus/psbt-korpus.json) through bdk-swift.
//
// Tests the bdk layer in Swift: Wallet.finalizePsbt and Psbt.extractTx, the same
// path as korpus-bdk (Rust). Every case with expect=accept must finalize and give
// a transaction byte-identical to tx_hex. This path verifies no signatures, so
// cases with expect=reject are not judged here; the number bdk alone accepts is
// printed. Psbt.finalize() is covered by BlakeFinalizeTests, and verification by
// BlakeExtractTests.
//
// Run with: TEST_RUNNER_BLAKE_KORPUS=<path or resource name> xcodebuild test ...

import Foundation
import XCTest
@testable import BitcoinDevKit

final class BlakeKorpusTests: XCTestCase {
    private func wallet(_ wallets: [String: [String: String]], _ kind: String) throws -> Wallet {
        let w = wallets[kind]!
        let path = w["path"]!.replacingOccurrences(of: "m/", with: "")
        let origin = "[\(w["xfp"]!)/\(path)]\(w["xpub"]!)"
        let (ext, int): (String, String)
        switch kind {
        case "wpkh": (ext, int) = ("wpkh(\(origin)/0/*)", "wpkh(\(origin)/1/*)")
        case "sh-wpkh": (ext, int) = ("sh(wpkh(\(origin)/0/*))", "sh(wpkh(\(origin)/1/*))")
        case "pkh": (ext, int) = ("pkh(\(origin)/0/*)", "pkh(\(origin)/1/*)")
        case "tr": (ext, int) = ("tr(\(origin)/0/*)", "tr(\(origin)/1/*)")
        default: throw NSError(domain: "korpus", code: 1)
        }
        return try Wallet(
            descriptor: Descriptor(descriptor: ext, networkKind: .test),
            changeDescriptor: Descriptor(descriptor: int, networkKind: .test),
            network: .regtest,
            persister: Persister.newInMemory()
        )
    }

    func testKorpus() throws {
        let data = try blakeKorpusData()
        let korpus = try JSONSerialization.jsonObject(with: data) as! [String: Any]
        let wallets = korpus["wallets"] as! [String: [String: String]]
        let cases = korpus["cases"] as! [[String: Any]]

        var acceptRight = 0, acceptTotal = 0, bdkAloneAccepts = 0, rejectTotal = 0
        for c in cases {
            let id = c["id"] as! String
            let accept = (c["expect"] as! String) == "accept"
            let want = c["tx_hex"] as? String
            var outcome: Result<String, Error>
            do {
                let psbt = try Psbt(psbtBase64: c["psbt"] as! String)
                let w = try wallet(wallets, c["type"] as! String)
                guard try w.finalizePsbt(psbt: psbt) else {
                    throw NSError(domain: "finalizePsbt: inte färdig", code: 2)
                }
                let tx = try psbt.extractTx()
                outcome = .success(tx.serialize().map { String(format: "%02x", $0) }.joined())
            } catch {
                outcome = .failure(error)
            }
            if accept {
                acceptTotal += 1
                if case .success(let hex) = outcome, hex == want {
                    acceptRight += 1
                    print("ok   \(id) godtas, tx identisk")
                } else {
                    print("FEL  \(id) väntat accept · \(outcome)")
                }
            } else {
                rejectTotal += 1
                if case .success = outcome { bdkAloneAccepts += 1 }
                print("     \(id) väntat reject · bdk ensam: \(outcome.isSuccess ? "godtar" : "avvisar: \(outcome)")")
            }
        }
        print("\n\(acceptRight) av \(acceptTotal) äkta rätt · bdk ensam godtar \(bdkAloneAccepts) av \(rejectTotal) manipulerade")
        XCTAssertEqual(acceptRight, acceptTotal)
        XCTAssertGreaterThan(acceptTotal, 0)
    }
}

private extension Result {
    var isSuccess: Bool { if case .success = self { return true } else { return false } }
}
