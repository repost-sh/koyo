/// A reference that doesn't keep what it refers to: a screen's session lives as long as the
/// screen.
package struct Weak<Value: AnyObject> {
    package weak var value: Value?

    package init(_ value: Value) { self.value = value }
}
