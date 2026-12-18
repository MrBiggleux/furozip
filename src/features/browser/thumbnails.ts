import { commands, type NodeId } from "../../ipc";

/** Side of a thumbnail in CSS pixels; drawn at twice that for Retina screens. */
export const THUMBNAIL = 80;

const MIME: Record<string, string> = {
  png: "image/png",
  jpg: "image/jpeg",
  jpeg: "image/jpeg",
  gif: "image/gif",
  webp: "image/webp",
  bmp: "image/bmp",
  ico: "image/x-icon",
  svg: "image/svg+xml",
  tif: "image/tiff",
  tiff: "image/tiff",
  heic: "image/heic",
  heif: "image/heic",
  avif: "image/avif",
};

/** The type WebKit needs to draw an image, from its name; `null`: not an image. */
export function imageMime(name: string): string | null {
  const dot = name.lastIndexOf(".");
  if (dot <= 0) return null;
  return MIME[name.slice(dot + 1).toLowerCase()] ?? null;
}

/**
 * At most `limit` tasks at a time, in the order they were added. A task not
 * yet started can be withdrawn: a tile scrolled out of sight before its turn
 * costs nothing.
 */
export function taskQueue(limit: number) {
  const waiting: Array<() => Promise<void>> = [];
  let running = 0;
  const next = () => {
    while (running < limit && waiting.length > 0) {
      const task = waiting.shift();
      if (!task) break;
      running += 1;
      void task().finally(() => {
        running -= 1;
        next();
      });
    }
  };
  return {
    /** Returns a function that withdraws the task if it has not started. */
    add(task: () => Promise<void>): () => void {
      waiting.push(task);
      next();
      return () => {
        const at = waiting.indexOf(task);
        if (at >= 0) waiting.splice(at, 1);
      };
    },
    get pending() {
      return waiting.length;
    },
  };
}

/**
 * Draws an image no larger than `side` × `side` device pixels and returns it
 * as a small PNG. The full picture is decoded once, then dropped: a folder of
 * photos keeps only their thumbnails in memory. Decoding happens in WebKit's
 * web content process, sandboxed, never in the app.
 */
async function shrink(bytes: ArrayBuffer, mime: string, side: number): Promise<Blob> {
  const source = URL.createObjectURL(new Blob([bytes], { type: mime }));
  try {
    const image = new Image();
    image.src = source;
    await image.decode();
    // a vector drawing may have no size of its own: give it the square
    const width = image.naturalWidth || side;
    const height = image.naturalHeight || side;
    const scale = Math.min(1, side / Math.max(width, height));
    const canvas = document.createElement("canvas");
    canvas.width = Math.max(1, Math.round(width * scale));
    canvas.height = Math.max(1, Math.round(height * scale));
    const context = canvas.getContext("2d");
    if (!context) throw new Error("no 2D canvas");
    context.imageSmoothingQuality = "high";
    context.drawImage(image, 0, 0, canvas.width, canvas.height);
    return await new Promise<Blob>((resolve, reject) =>
      canvas.toBlob((blob) => (blob ? resolve(blob) : reject(new Error("toBlob"))), "image/png"),
    );
  } finally {
    URL.revokeObjectURL(source);
  }
}

/** A thumbnail's state: being read, drawn (its `blob:` URL), or not possible. */
export type Thumbnail = { status: "loading" } | { status: "ready"; url: string } | { status: "none" };

/**
 * The thumbnails of one view. Two are read at a time: 7zz runs once for each,
 * and a solid 7z decompresses from the start of its block every time. Results
 * are kept while the view is shown, so scrolling back is free; `dispose`
 * revokes every URL.
 */
export function thumbnailCache(session: number, view: number) {
  const queue = taskQueue(2);
  const done = new Map<NodeId, Thumbnail>();
  const urls = new Set<string>();
  let disposed = false;

  return {
    get(node: NodeId): Thumbnail | undefined {
      return done.get(node);
    },
    /** Reads the thumbnail once; `onDone` is called unless withdrawn first. */
    request(node: NodeId, mime: string, onDone: (result: Thumbnail) => void): () => void {
      let wanted = true;
      const withdraw = queue.add(async () => {
        if (!wanted || disposed) return;
        let result: Thumbnail = { status: "none" };
        try {
          const bytes = await commands.thumbnail(session, view, node);
          const blob = await shrink(bytes, mime, THUMBNAIL * 2);
          if (!disposed) {
            const url = URL.createObjectURL(blob);
            urls.add(url);
            result = { status: "ready", url };
          }
        } catch {
          // too large, locked, damaged, cancelled: the type icon stays
        }
        if (disposed) return;
        done.set(node, result);
        if (wanted) onDone(result);
      });
      return () => {
        wanted = false;
        withdraw();
      };
    },
    dispose() {
      disposed = true;
      for (const url of urls) URL.revokeObjectURL(url);
      urls.clear();
      done.clear();
    },
  };
}

export type ThumbnailCache = ReturnType<typeof thumbnailCache>;
