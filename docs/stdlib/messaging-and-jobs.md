# Messaging, Jobs, Mail & Workflows

## Message Broker (`messages.*`)

Unified pub/sub interface for Kafka/RabbitMQ (with local in-memory fallback):

```jam
messages.connect(settings.get("mq.url", "memory://"))

messages.subscribe("orders.created", function(msg) {
    log.info("Order event", { payload: msg.payload })
    messages.done("orders.created", msg.id)
})

messages.publish("orders.created", { orderId: 101 })
```

## Background Job Queue (`job.*`)

```jam
job.handle("send_receipt", function(payload) {
    log.info("Sending receipt", payload)
})

job.enqueue("send_receipt", { orderId: 101 }, { retries: 3, delay: 5 seconds })
fixed failed = job.deadLetters()
```

## Email (`mail.*`) & Webhooks (`notify.*`)

```jam
mail.send({
    to: "user@example.com",
    subject: "Welcome!",
    body: "Thanks for signing up.",
    html: "<h1>Thanks for signing up!</h1>"
})

notify.webhook("https://hooks.example.com/events", { event: "order.paid" })
```

## Stateful Workflow Engine (`workflow.*`)

```jam
workflow.define("loan_approval", [step("submit"), step("review"), step("approve")])
fixed wfId = workflow.start("loan_approval", { amount: 5000 })
workflow.advance(wfId, "review", "manager@example.com")
show(workflow.status(wfId))
```

## See Also
- [`@Schedule`](decorators.md)
- [`background`, `wait for`, `sleep`](../functions/background-wait-sleep.md)
