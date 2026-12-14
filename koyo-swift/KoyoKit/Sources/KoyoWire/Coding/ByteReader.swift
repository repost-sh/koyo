/// Bytes read in order, every number little-endian, as the core packs what it hands the app: a
/// terminal's screen, a sprite's shapes. A read past the end throws what `short` makes of how many
/// bytes there are and how far the read needed them to reach.
package struct ByteReader<Failure: Error> {
    private let bytes: [UInt8]
    /// Where the next read starts.
    private(set) var at = 0
    private let short: (_ count: Int, _ needed: Int) -> Failure

    package init(_ bytes: [UInt8], short: @escaping (_ count: Int, _ needed: Int) -> Failure) {
        self.bytes = bytes
        self.short = short
    }

    /// How many bytes are left unread.
    var left: Int { bytes.count - at }

    mutating func take(_ count: Int) throws(Failure) -> ArraySlice<UInt8> {
        guard at + count <= bytes.count else { throw short(bytes.count, at + count) }
        defer { at += count }
        return bytes[at..<at + count]
    }

    package mutating func u8() throws(Failure) -> UInt8 { try take(1).first ?? 0 }

    package mutating func u16() throws(Failure) -> UInt16 {
        let pair = try take(2)
        return UInt16(pair[pair.startIndex]) | UInt16(pair[pair.startIndex + 1]) << 8
    }

    package mutating func u32() throws(Failure) -> UInt32 {
        try take(4).reversed().reduce(UInt32(0)) { $0 << 8 | UInt32($1) }
    }

    mutating func u64() throws(Failure) -> UInt64 {
        try take(8).reversed().reduce(UInt64(0)) { $0 << 8 | UInt64($1) }
    }
}
