/// A reference that doesn't keep what it refers to: a screen's session lives as long as the
/// screen.
struct Weak<Value: AnyObject> {
    weak var value: Value?

    init(_ value: Value) { self.value = value }
}
