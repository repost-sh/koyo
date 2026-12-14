import Darwin
import Foundation

/// The test host's control line (`phone_host serve`): one command a connection, answered on a
/// line, over loopback, which the Simulator shares with this Mac.
struct ControlLine {
    let host: String
    let port: UInt16

    struct Failed: Error, CustomStringConvertible {
        let description: String
    }

    /// The host's answer to `command`.
    func ask(_ command: String) throws -> String {
        let socket = Darwin.socket(AF_INET, SOCK_STREAM, 0)
        guard socket >= 0 else { throw Failed(description: "no socket: \(errno)") }
        defer { close(socket) }
        var address = sockaddr_in()
        address.sin_family = sa_family_t(AF_INET)
        address.sin_port = port.bigEndian
        guard inet_pton(AF_INET, host, &address.sin_addr) == 1 else {
            throw Failed(description: "\(host) isn't an IPv4 address")
        }
        let connected = withUnsafePointer(to: &address) {
            $0.withMemoryRebound(to: sockaddr.self, capacity: 1) {
                connect(socket, $0, socklen_t(MemoryLayout<sockaddr_in>.size))
            }
        }
        guard connected == 0 else {
            throw Failed(description: "can't reach \(host):\(port): \(errno)")
        }
        let line = Array("\(command)\n".utf8)
        guard write(socket, line, line.count) == line.count else {
            throw Failed(description: "couldn't say \(command): \(errno)")
        }
        var answer: [UInt8] = []
        var buffer = [UInt8](repeating: 0, count: 512)
        while true {
            let count = read(socket, &buffer, buffer.count)
            guard count > 0 else { break }
            answer += buffer[..<count]
        }
        return String(decoding: answer, as: UTF8.self).trimmingCharacters(
            in: .whitespacesAndNewlines
        )
    }
}
