import { formatPrice } from "./price.ts";

export type Section = {
  id: string;
  name: string;
  seat_count: number;
  price_minor: number | null;
};

export function sectionPriceLabel(section: Section, currency: string): string {
  if (section.price_minor !== null) {
    return `${section.name}: ${formatPrice(section.price_minor, currency)}`;
  }
  return `${section.name}: not on sale`;
}

export function isOnSale(section: Section): boolean {
  return typeof section.price_minor === "number";
}
