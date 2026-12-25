# The Launchpad

nit's home page lists your reviews, the comments you haven't posted, and the pull requests waiting for you.

It is at `http://nit.localhost:5486`. The list has the pull requests waiting for you, then the reviews open now, then the earlier ones, newest first. The sidebar narrows it to one of those, to the ones you archived or to one repository. Type in the filter to find one by its title, branch, number or author.

The disc on a row fills as you view its files. The number beside the time counts the comments you haven't posted.

Press `kbd:Space` to see the review you're on beside the list: what to look closely at, which parts of the code it changes the most, and how far you got. Open a part to see its files, and click one to open the review there.

## Waiting for you

Pull requests that ask for your review are listed too. nit asks GitHub for them when the page opens, and again when you press `kbd:r`. If GitHub doesn't answer, the list says so beside the filter. The preview shows a pull request's description before you open it.

## Keys

| Key | What it does |
| --- | --- |
| `kbd:j` `kbd:k` | Move down and up the list |
| `kbd:Space` | Show it beside the list |
| `kbd:Enter` | Open the review |
| `kbd:e` | Archive the review |
| `kbd:Mod+z` | Undo |
| `kbd:r` | Ask GitHub again |

## Open a pull request from GitHub

On a Mac, put `nit://` in front of a pull request's address to open it in nit, as in `nit://github.com/acme/shop/pull/7`. The Open in nit bookmark, in Settings → Connections, does this from the pull request's page.
