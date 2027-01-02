import { readlinkSync } from "node:fs";
import { LINUX, uid } from "./paths.ts";

const PID_NAMESPACE = /^pid:\[\d+\]$/;
const INITIAL_PID_NAMESPACE = "pid:[4026531836]";
const OVERFLOW_UID = 65534;

export function hidesPids(linux = LINUX, user = uid(), namespace: () => string = () => readlinkSync("/proc/self/ns/pid")): boolean {
  if (!linux || user === OVERFLOW_UID) return false;
  try {
    const name = namespace();
    return PID_NAMESPACE.test(name) && name !== INITIAL_PID_NAMESPACE;
  } catch {
    return false;
  }
}

export function servedByPid(peer: number, pid: number, hidden: () => boolean = hidesPids): boolean {
  return peer === pid || (peer === 0 && hidden());
}
