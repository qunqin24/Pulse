// Copyright (c) 2026 qunqin24. Licensed under the Apache License, Version 2.0.
import CryptoKit
import Foundation

// Check the generated signature against the public key shipped to users.
// Successful signing alone would accept a different, otherwise valid key.
let args = CommandLine.arguments
guard args.count == 4,
      let archive = try? Data(contentsOf: URL(fileURLWithPath: args[1]), options: .mappedIfSafe),
      let signature = Data(base64Encoded: args[2]),
      let text = try? String(contentsOfFile: args[3], encoding: .utf8),
      let bytes = Data(base64Encoded: text.trimmingCharacters(in: .whitespacesAndNewlines)),
      let key = try? Curve25519.Signing.PublicKey(rawRepresentation: bytes),
      key.isValidSignature(signature, for: archive)
else {
    FileHandle.standardError.write(Data("The update signature does not match the archive and bundled public key.\n".utf8))
    exit(1)
}
