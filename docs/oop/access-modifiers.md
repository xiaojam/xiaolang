# `public`, `private`, and `protected`

Control access to class fields and methods. Violations raise a catchable `AccessError`.

| Modifier | Accessible From |
| :--- | :--- |
| `public` (default) | Anywhere |
| `private` | Only inside the declaring `class` |
| `protected` | Inside the declaring `class` and subclasses (`extends`) |

## Example

```jam
class BankAccount {
    private set balance: number

    create(initial: number) {
        this.balance = initial
    }

    public function deposit(amount: number) {
        this.balance = this.balance + amount
    }

    public function getBalance(): number {
        return this.balance
    }
}

fixed acc = make BankAccount(100)
acc.deposit(50)
show(acc.getBalance()) // 150
// show(acc.balance)   // AccessError: 'balance' is private to BankAccount
```

## See Also
- [`class`](class.md)
- [`fixed`](../variables/fixed.md)
