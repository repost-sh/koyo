@preconcurrency import AVFoundation
import KoyoPhone
import SwiftUI

/// What the camera does with each code it reads, on the main thread.
typealias CodeFound = @MainActor @Sendable (String) -> Void

/// The camera, reading QR codes, as AVFoundation does, calling `found` with each code it reads,
/// as often as it reads one, and saying it's the camera aloud. The system asks for the camera
/// the first time, with the sentence the app's Info.plist gives.
struct CameraScanner: UIViewRepresentable {
    let found: CodeFound

    func makeUIView(context: Context) -> CameraPreview {
        let preview = CameraPreview(found: found)
        preview.isAccessibilityElement = true
        preview.accessibilityLabel = Words.camera
        return preview
    }

    func updateUIView(_ view: CameraPreview, context: Context) {}

    static func dismantleUIView(_ view: CameraPreview, coordinator: ()) {
        view.stop()
    }
}

/// The camera's picture, and the session that reads codes from it, run off the main thread as
/// AVFoundation asks.
final class CameraPreview: UIView {
    override static var layerClass: AnyClass { AVCaptureVideoPreviewLayer.self }

    private let session = AVCaptureSession()
    private let reader: CodeReader
    private let queue = DispatchQueue(label: "\(Diagnostics.subsystem).camera")

    init(found: @escaping CodeFound) {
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
    private let found: CodeFound

    init(found: @escaping CodeFound) {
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
