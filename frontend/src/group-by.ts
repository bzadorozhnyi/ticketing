export function groupBy<T, K>(items: readonly T[], keyOf: (item: T) => K): Map<K, T[]> {
    const groupedItems = new Map<K, T[]>();

    for (const item of items) {
        const key = keyOf(item);
        const itemGroup = groupedItems.get(key) ?? [];
        itemGroup.push(item);

        groupedItems.set(key, itemGroup);
    }

    return groupedItems
}
