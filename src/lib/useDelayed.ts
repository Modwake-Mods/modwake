import { useEffect, useState } from "react";

/**
 * `flag`, but only once it has stayed true for `delay` milliseconds. It turns
 * false at once. Keeps quick operations, such as most automatic
 * deployments, from flashing the interface.
 */
export function useDelayed(flag: boolean, delay = 1000): boolean {
  const [shown, setShown] = useState(false);
  useEffect(() => {
    if (!flag) {
      const reset = setTimeout(() => setShown(false), 0);
      return () => clearTimeout(reset);
    }
    const timer = setTimeout(() => setShown(true), delay);
    return () => clearTimeout(timer);
  }, [flag, delay]);
  return flag && shown;
}
