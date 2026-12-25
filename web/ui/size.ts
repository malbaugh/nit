/** A file's size, as short as it stays exact enough to compare: "82 B", "3.4 KB", "1.2 MB". */
export const fileSize = (bytes: number) =>
  bytes < 1024
    ? `${bytes} B`
    : bytes < 1024 * 1024
      ? `${(bytes / 1024).toFixed(1)} KB`
      : `${(bytes / 1024 / 1024).toFixed(1)} MB`;

/** A number as nit writes every count: "20,000". */
export const count = (n: number) => n.toLocaleString("en");

/** A count where there is room for four characters: "999", "1.2k", "20k". */
export const shortCount = (n: number) => (n < 1000 ? String(n) : `${Number((n / 1000).toFixed(n < 9950 ? 1 : 0))}k`);
