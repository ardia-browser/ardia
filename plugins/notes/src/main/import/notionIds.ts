import { hex } from "../../shared/bytes";
import { Sha256 } from "../sha256";

const shortHash = (text: string) => hex(new Sha256().update(new TextEncoder().encode(text)).digest().subarray(0, 6));

export const exportPageId = (workspace: string, key: string) => shortHash(`notion-export:${workspace}:${key}`);
