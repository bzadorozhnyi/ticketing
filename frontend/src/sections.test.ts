import { expect, test } from "vitest";
import { isOnSale, sectionPriceLabel } from "./sections.ts";

const NBSP = "\u00a0";

test.each([
  { price: 90000, expected: true },
  { price: 0, expected: true },
  { price: null, expected: false },
])("a section with the price $price: on sale is $expected", ({ price, expected }) => {
  const section = { id: "1", name: "Parter", seat_count: 10, price_minor: price };

  expect(isOnSale(section)).toBe(expected);
});

test("shows the price of a free section", () => {
  const section = { id: "1", name: "Standing", seat_count: 5, price_minor: 0 };

  expect(sectionPriceLabel(section, "UAH")).toBe(`Standing: UAH${NBSP}0.00`);
});

test("shows that a section is not on sale", () => {
  const section = { id: "1", name: "Standing", seat_count: 5, price_minor: null };

  expect(sectionPriceLabel(section, "UAH")).toBe("Standing: not on sale");
});
