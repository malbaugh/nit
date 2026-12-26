# Merge conflicts

See which files would conflict before you merge, and resolve them without leaving the review.

## Before you merge

When the base has new commits, a badge in the file list says how many files would conflict with it. Its menu lists them, and the names the base removed or changed that this change still uses.

## Resolve here

Pick Merge and resolve here from the badge's menu. nit starts the merge and shows the whole file as it will be. Where the two sides conflict it splits in two, side by side, and becomes one again once you take a side.

![Taking each side of a conflict in turn, with the result under them, and marking the file resolved](/demos/conflicts)

| Keys | What they do |
| --- | --- |
| `key:conflict-ours` | Take yours, the current side |
| `key:conflict-theirs` | Take theirs, the incoming side |
| `key:conflict-both` | Take both, yours first |
| `key:conflict-both-reversed` | Take both, theirs first |
| `key:conflict-edit` | Type the result |
| `key:conflict-wand` | Resolve what the rules can |
| `key:conflict-undo` | Undo the last pick |
| `key:conflict-clear` | Put the conflict back as it was |
| `key:conflict-next` `key:conflict-prev` | Next and previous conflict |
| `key:conflict-next-file` `key:conflict-prev-file` | Next and previous file in conflict |
| `key:conflict-resolve` | Mark the file resolved |

A file that can't be merged by lines, such as an image, a lockfile or one a side deleted, shows what each side did to it. Take one of them whole.

## Finish or abort

nit stages what you resolve and leaves the commit to you. A resolved file shows what the result changes on each side, and Put back in conflict undoes it until you commit. Abort the merge puts your checkout back as it was before it.

A merge you started outside nit shows here too: Resolve conflicts in `kbd:Mod+k` opens it.
