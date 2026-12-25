/** What the search in the left pane lets the rest of the page do while it is drawn: put the cursor in its field. */
export const search: { focus: (() => void) | null } = { focus: null };
