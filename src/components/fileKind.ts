/** What a file holds, guessed from its name: it picks the icon and its colour. */
export type FileKind =
  | "image"
  | "video"
  | "audio"
  | "pdf"
  | "text"
  | "document"
  | "spreadsheet"
  | "presentation"
  | "code"
  | "archive"
  | "disk"
  | "font"
  | "app"
  | "other";

const EXTENSIONS: Record<Exclude<FileKind, "other">, readonly string[]> = {
  image: [
    "png", "jpg", "jpeg", "gif", "webp", "heic", "heif", "avif", "bmp", "tif", "tiff", "svg", "ico", "icns",
    "psd", "raw", "cr2", "cr3", "nef", "arw", "dng",
  ],
  video: ["mp4", "m4v", "mov", "avi", "mkv", "webm", "wmv", "flv", "mpg", "mpeg", "3gp"],
  audio: ["mp3", "m4a", "aac", "wav", "aif", "aiff", "flac", "ogg", "opus", "wma", "alac", "mid", "midi"],
  pdf: ["pdf"],
  text: ["txt", "md", "markdown", "rtf", "log", "nfo", "csv", "tsv"],
  document: ["doc", "docx", "odt", "pages", "epub", "tex"],
  spreadsheet: ["xls", "xlsx", "ods", "numbers"],
  presentation: ["ppt", "pptx", "odp", "key"],
  code: [
    "js", "mjs", "cjs", "jsx", "ts", "tsx", "json", "xml", "yaml", "yml", "toml", "ini", "html", "htm", "css",
    "scss", "rs", "cs", "java", "kt", "swift", "py", "rb", "go", "c", "h", "cpp", "hpp", "m", "php", "sh",
    "zsh", "bash", "sql", "lua", "pl", "r", "dart", "vue", "svelte", "gradle", "csproj", "sln", "plist",
  ],
  archive: [
    "zip", "7z", "rar", "tar", "gz", "tgz", "bz2", "tbz", "tbz2", "xz", "txz", "zst", "lz", "lzma", "cab",
    "arj", "jar", "war", "cpio", "rpm", "deb", "xar", "pkg", "apk", "wim",
  ],
  disk: ["dmg", "iso", "img", "vhd", "vhdx", "vmdk", "sparseimage", "sparsebundle"],
  font: ["ttf", "otf", "woff", "woff2", "ttc"],
  app: ["exe", "msi", "app", "bin", "command", "dll", "dylib", "so"],
};

const BY_EXTENSION = new Map<string, FileKind>(
  Object.entries(EXTENSIONS).flatMap(([kind, extensions]) => extensions.map((e) => [e, kind as FileKind])),
);

/** From the last extension: `photo.JPG` is an image, `site.tar.gz` an archive. */
export function fileKind(name: string): FileKind {
  const dot = name.lastIndexOf(".");
  // no extension, or a dot file such as `.gitignore`
  if (dot <= 0 || dot === name.length - 1) return "other";
  return BY_EXTENSION.get(name.slice(dot + 1).toLowerCase()) ?? "other";
}
