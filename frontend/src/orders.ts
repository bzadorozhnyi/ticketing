export type OrderState =
  | { status: "pending" }
  | { status: "confirmed" }
  | { status: "failed"; reason: string | null }
  | { status: "unknown"; raw: string };

export function toOrderState(status: string, failureReason: string | null): OrderState {
  switch (status) {
    case "pending":
    case "confirmed":
      return { status };
    case "failed":
      return { status, reason: failureReason };
    default:
      return { status: "unknown", raw: status };
  }
}

export function orderMessage(order: OrderState): string {
  switch (order.status) {
    case "pending":
      return "Payment in progress";
    case "confirmed":
      return "Tickets are yours";
    case "failed":
      if (order.reason === "card_declined") {
        return "Your card was declined";
      }
      return "Order failed";
    case "unknown":
      return `Unknown order status: ${order.raw}`;
  }
}
