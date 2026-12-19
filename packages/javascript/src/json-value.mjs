export const max = 1024 * 1024;
export class PayloadLimit extends RangeError {}

// Reject values that JSON.stringify would silently coerce or omit. Copy own
// data properties only; do not invoke getters or custom serialization.
export function jsonValue(value, seen = new Set(), budget = { left: max }, depth = 0) {
  if (--budget.left < 0) throw new PayloadLimit();
  if (depth > 64) throw new RangeError();
  if (typeof value === 'string') {
    budget.left -= value.length;
    if (budget.left < 0) throw new PayloadLimit();
    return value;
  }
  if (value === null || typeof value === 'boolean') return value;
  if (typeof value === 'number' && Number.isFinite(value) &&
      (!Number.isInteger(value) || Number.isSafeInteger(value))) return value;
  if (typeof value !== 'object' || seen.has(value)) throw new TypeError();
  seen.add(value);
  let result;
  if (Array.isArray(value)) {
    if (value.length > budget.left) throw new PayloadLimit();
    if (Reflect.ownKeys(value).length !== value.length + 1) throw new TypeError();
    result = [];
    for (let i = 0; i < value.length; i++) {
      const field = Object.getOwnPropertyDescriptor(value, i);
      if (!field || !Object.hasOwn(field, 'value')) throw new TypeError();
      result.push(jsonValue(field.value, seen, budget, depth + 1));
    }
  } else {
    const proto = Object.getPrototypeOf(value);
    if (proto !== null && proto !== Object.prototype) throw new TypeError();
    result = Object.create(null);
    for (const key of Reflect.ownKeys(value)) {
      const field = Object.getOwnPropertyDescriptor(value, key);
      if (typeof key !== 'string' || !field.enumerable || !Object.hasOwn(field, 'value'))
        throw new TypeError();
      budget.left -= key.length;
      result[key] = jsonValue(field.value, seen, budget, depth + 1);
    }
  }
  seen.delete(value);
  return result;
}

