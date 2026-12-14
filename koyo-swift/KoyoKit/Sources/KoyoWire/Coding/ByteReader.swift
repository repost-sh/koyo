/// Bytes read in order, every number little-endian, as the core packs what it hands the app: a
/// terminal's screen, a sprite's shapes. It reads them where they are, copying none, so it's
/// good only while they are: inside the `withUnsafeBytes`, or the call the core hands them in,
/// that lends them. A read past the end throws what `short` makes of how many bytes there are
/// and how far the read needed them to reach.
package struct ByteReader<Failure: Error> {
    private let bytes: UnsafeRawBufferPointer
    /// Where the next read starts.
    private(set) var at = 0
    private let short: (_ count: Int, _ needed: Int) -> Failure

    package init(
        _ bytes: UnsafeRawBufferPointer,
        short: @escaping (_ count: Int, _ needed: Int) -> Failure
    ) {
        self.bytes = bytes
        self.short = short
    }

    /// How many bytes are left unread.
    var left: Int { bytes.count - at }

    /// The next `count` bytes, good as long as the reader is.
    mutating func take(_ count: Int) throws(Failure) -> UnsafeRawBufferPointer {
        guard count <= bytes.count - at else { throw short(bytes.count, at + count) }
        defer { at += count }
        return UnsafeRawBufferPointer(rebasing: bytes[at..<at + count])
    }

    package mutating func u8() throws(Failure) -> UInt8 { try take(1)[0] }

    package mutating func u16() throws(Failure) -> UInt16 {
        UInt16(littleEndian: try take(2).loadUnaligned(as: UInt16.self))
    }

    package mutating func u32() throws(Failure) -> UInt32 {
        UInt32(littleEndian: try take(4).loadUnaligned(as: UInt32.self))
    }

    mutating func u64() throws(Failure) -> UInt64 {
        UInt64(littleEndian: try take(8).loadUnaligned(as: UInt64.self))
    }
}
