# `class`, `create`, `make`, `extends`, and `super`

Xiaolang supports true Object-Oriented Programming with plain-English keywords: `class`, `create` (constructor), `make` (instantiation), `extends` (inheritance), and `super` (parent reference).

## Defining & Instantiating a Class

```jam
class Animal {
    set name: text

    create(name: text) {
        this.name = name
    }

    function speak() {
        return "${this.name} makes a sound"
    }
}

class Dog extends Animal {
    set breed: text

    create(name: text, breed: text) {
        super.create(name)
        this.breed = breed
    }

    override function speak() {
        return "${super.speak()} (Woof!)"
    }
}

fixed dog = make Dog("Rex", "Husky")
show(dog.speak()) // Rex makes a sound (Woof!)
show(dog is Dog)  // true
```

## See Also
- [`public`, `private`, `protected`](access-modifiers.md)
- [`abstract`, `override`, `shared`](abstract-and-override.md)
- [`interface` & `implements`](interface.md)
