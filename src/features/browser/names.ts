/** How much of a file's name comes before its extension; all of « .profile ». « .tar.gz » counts as one. */
export function stemLength(name: string): number {
  const extension = /(?:\.tar)?\.[^.\s]+$/i.exec(name);
  return extension && extension.index > 0 ? extension.index : name.length;
}
