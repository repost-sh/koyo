import Metal
import Synchronization

/// The buffers a renderer's instances go to the GPU in, each written again only once the frame
/// that last read it is done: a frame takes one no frame still reads, large enough, or makes one
/// when every one is still read, so a renderer keeps as many as it has frames in flight at once.
@MainActor
final class InstanceRing {
    private struct Slot {
        let buffer: any MTLBuffer
        let read = Read()
    }

    /// Whether the last frame to read a buffer is done, which its command buffer says as it
    /// completes, on a thread of Metal's.
    private final class Read: Sendable {
        let done = Atomic(true)
    }

    private var slots: [Slot] = []
    private let device: any MTLDevice

    init(device: any MTLDevice) {
        self.device = device
    }

    /// A buffer of `length` bytes or more no frame reads, read by `frame` until it completes.
    func take(_ length: Int, for frame: any MTLCommandBuffer) -> (any MTLBuffer)? {
        let free = slots.firstIndex { $0.read.done.load(ordering: .acquiring) }
        let slot: Slot
        if let free, slots[free].buffer.length >= length {
            slot = slots[free]
        } else {
            let rounded = (max(length, 1) + Self.step - 1) / Self.step * Self.step
            guard let made = device.makeBuffer(length: rounded, options: .storageModeShared) else {
                return nil
            }
            slot = Slot(buffer: made)
            if let free { slots[free] = slot } else { slots.append(slot) }
        }
        let read = slot.read
        read.done.store(false, ordering: .relaxed)
        frame.addCompletedHandler { _ in read.done.store(true, ordering: .releasing) }
        return slot.buffer
    }

    /// What a buffer's length is a multiple of.
    private static let step = 64 * 1024
}
