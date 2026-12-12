import { createConnection } from "node:net";
import { createInterface } from "node:readline";

import { helloLine } from "./protocol";

/** What the link calls back with: each line Koyo sends, and the link's end. */
export interface LinkEvents {
  readonly line: (text: string) => void;
  readonly ended: (why: string) => void;
}

/**
 * Connects to the socket Koyo listens on at `path` and says hello for `folder`, which waits for
 * the connection; nothing else is said. The link isn't made again once it ends: it lives as
 * long as this window's extension host. What's returned closes it.
 */
export function openLink(path: string, folder: string, events: LinkEvents): () => void {
  const socket = createConnection(path);
  socket.setEncoding("utf8");
  let open = true;
  const end = (why: string): void => {
    if (open) {
      open = false;
      events.ended(why);
    }
  };
  socket.on("error", (error) => {
    end(error.message);
  });
  socket.on("close", () => {
    end("Koyo closed the link");
  });
  createInterface({ input: socket, crlfDelay: Infinity }).on("line", (text) => {
    events.line(text);
  });
  socket.write(helloLine(folder));
  return () => {
    socket.end();
  };
}
