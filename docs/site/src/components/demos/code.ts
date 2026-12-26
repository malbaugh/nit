// The code the examples show: nit's own, read off nit by scripts/shots/code.ts with its lines, marks and colours.
import code from "./code.json";

/** A piece of a line: its colour's place in the palette, its text, and 1 when it is what changed in the line. */
type Piece = [color: number, text: string, isChanged?: number];

/** A line of a diff: its number, whether it was added or removed, and its text. */
export type Row = {
	n: number;
	k?: "add" | "del";
	t: Piece[];
	/** The beats it is there for, when not all of them. */
	at?: string;
	/** The beats the reader's cursor is on it. */
	cursor?: string;
	/** The beats it is lit, as the line a jump landed on. */
	lit?: string;
};

export const FILES = code.files as unknown as Record<keyof typeof code.files, Row[]>;

/** The lines `from` to `to` of a file as the change leaves it, without what it marks. */
export const after = (rows: Row[], from: number, to: number): Row[] =>
	rows.filter((r) => r.k !== "del" && r.n >= from && r.n <= to).map((r) => ({ n: r.n, t: r.t.map(([color, text]) => [color, text]) }));

const escape = (text: string) => text.replace(/&/g, "&amp;").replace(/</g, "&lt;");

/** A line as nit draws it, with `hit` marked wherever a search found it. */
export function highlight({ t }: Row, hit?: string) {
	let html = "";
	let isMarked = false;
	for (const [color, text, isChanged] of t) {
		if (!!isChanged !== isMarked) html += isChanged ? '<mark class="w">' : "</mark>";
		isMarked = !!isChanged;
		const words = hit ? escape(text).replaceAll(hit, `<mark class="hit">${hit}</mark>`) : escape(text);
		html += text.trim() ? `<i style="color:${code.palette[color]}">${words}</i>` : text;
	}
	return html + (isMarked ? "</mark>" : "");
}
