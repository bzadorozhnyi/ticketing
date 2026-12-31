export function formatPrice(amountMinor: number, currency: string): string {
  return new Intl.NumberFormat("en", { style: "currency", currency: currency }).format(
    amountMinor / 100,
  );
}
