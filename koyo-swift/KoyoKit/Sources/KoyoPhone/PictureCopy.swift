/// How much of a picture the phone reads: a light copy at a tile's size or at the screen's, or the
/// file as its host keeps it.
package enum PictureCopy: Hashable, Sendable {
    case thumbnail, screen, whole
}
