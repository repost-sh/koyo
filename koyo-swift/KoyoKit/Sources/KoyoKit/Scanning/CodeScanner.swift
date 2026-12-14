@preconcurrency import AVFoundation
import SwiftUI

/// What reads a host's code for the join screen: the camera on a phone; in a test, or a debug
/// build told one at launch, a stand-in that yields a code it was given. Scanning is the
/// phone's only way in (`docs/remote.md` 10.3), so there is no other.
@MainActor
public protocol CodeScanner {
    /// The view that scans, calling `found` with each code it reads, as often as it reads one.
    func view(found: @escaping @MainActor @Sendable (String) -> Void) -> AnyView
}

/// The camera, reading QR codes, as AVFoundation does. The system asks for the camera the
/// first time, with the sentence the app's Info.plist gives.
public struct CameraScanner: CodeScanner {
    public init() {}

    public func view(found: @escaping @MainActor @Sendable (String) -> Void) -> AnyView {
        AnyView(CameraView(found: found).accessibilityLabel("Camera"))
    }
}

private struct CameraView: UIViewRepresentable {
    let found: @MainActor @Sendable (String) -> Void

    func makeUIView(context: Context) -> CameraPreview {
        CameraPreview(found: found)
    }

    func updateUIView(_ view: CameraPreview, context: Context) {}

    static func dismantleUIView(_ view: CameraPreview, coordinator: ()) {
        view.stop()
    }
}

/// The camera's picture, and the session that reads codes from it, run off the main thread as
/// AVFoundation asks.
final class CameraPreview: UIView {
    override class var layerClass: AnyClass { AVCaptureVideoPreviewLayer.self }

    private let session = AVCaptureSession()
    private let reader: CodeReader
    private let queue = DispatchQueue(label: "\(Diagnostics.subsystem).camera")

    init(found: @escaping @MainActor @Sendable (String) -> Void) {
        reader = CodeReader(found: found)
        super.init(frame: .zero)
        backgroundColor = .black
        if let preview = layer as? AVCaptureVideoPreviewLayer {
            preview.session = session
            preview.videoGravity = .resizeAspectFill
        }
        let session = session
        let reader = reader
        queue.async {
            guard let camera = AVCaptureDevice.default(for: .video),
                let input = try? AVCaptureDeviceInput(device: camera),
                session.canAddInput(input)
            else { return }
            session.addInput(input)
            let output = AVCaptureMetadataOutput()
            guard session.canAddOutput(output) else { return }
            session.addOutput(output)
            output.setMetadataObjectsDelegate(reader, queue: .main)
            output.metadataObjectTypes = [.qr]
            session.startRunning()
        }
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { nil }

    func stop() {
        let session = session
        queue.async { session.stopRunning() }
    }
}

/// Hands each QR code the camera reads to the join screen, on the main queue.
private final class CodeReader: NSObject, AVCaptureMetadataOutputObjectsDelegate, Sendable {
    private let found: @MainActor @Sendable (String) -> Void

    init(found: @escaping @MainActor @Sendable (String) -> Void) {
        self.found = found
    }

    func metadataOutput(
        _ output: AVCaptureMetadataOutput,
        didOutput objects: [AVMetadataObject],
        from connection: AVCaptureConnection
    ) {
        let codes = objects.compactMap { ($0 as? AVMetadataMachineReadableCodeObject)?.stringValue }
        MainActor.assumeIsolated {
            for code in codes { found(code) }
        }
    }
}
