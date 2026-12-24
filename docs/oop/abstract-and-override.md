# `abstract`, `override`, and `shared`

- `abstract class` defines a base class that **cannot be instantiated directly** with `make`.
- `override` explicitly marks a method overriding a parent class or interface method.
- `shared` defines class-level (static) fields and methods accessed via `ClassName.member`.

## Example

```jam
abstract class Shape {
    shared set count: number = 0

    shared function getCount(): number {
        return Shape.count
    }

    abstract function area(): decimal
}

class Circle extends Shape {
    fixed radius: decimal

    create(radius: decimal) {
        this.radius = radius
        Shape.count = Shape.count + 1
    }

    override function area(): decimal {
        return 3.14159 * this.radius * this.radius
    }
}

// make Shape() // Error: cannot instantiate abstract class Shape
fixed c = make Circle(2.0)
show(c.area())          // 12.56636
show(Shape.getCount())  // 1
```

## See Also
- [`class`](class.md)
- [`interface` & `implements`](interface.md)
