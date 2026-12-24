# `interface` & `implements`

An `interface` defines a contract of methods that a `class` must implement using `implements`.

## Example

```jam
interface Notifier {
    function send(recipient: text, message: text): yesno
}

class EmailNotifier implements Notifier {
    override function send(recipient: text, message: text): yesno {
        show("Email to ${recipient}: ${message}")
        return true
    }
}

fixed notifier = make EmailNotifier()
notifier.send("budi@example.com", "Welcome!")
```

## See Also
- [`abstract`, `override`, `shared`](abstract-and-override.md)
- [`class`](class.md)
