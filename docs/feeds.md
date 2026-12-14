# Feeds

Holmlet's feed reader follows RSS (0.9x, 1.0 and 2.0), Atom 1.0 and JSON Feed 1.1 feeds, fetches them in the background and keeps their articles on the PC, so they read offline. Turn the tool on in **Settings → Tools**; it is off by default.

## Subscribing

Open **Settings → Feeds** and paste a site's or a feed's address. When the address is a page, Holmlet finds its feed: the feeds the page names, else the usual places at the site's root (`/feed`, `/rss`, `/rss.xml`, `/atom.xml`, `/index.xml`, `/feed.json`). With one feed it subscribes at once; with several it asks which. Pick a folder before adding to file it there. The feed is fetched right away.

Each feed shows its state: when it was last fetched, its error, or that the site says it no longer exists, with **Resume** to try it again. Give it a name of its own (leave it empty for the feed's title), move it to another folder, choose how often it is fetched, allow its remote images, or unsubscribe, which asks a second press and removes its articles. Folders are added, renamed where they are shown, and removed with a second press; their feeds stay, out of any folder.

**Import** reads an OPML file (from Feedly, Inoreader, NetNewsWire and the like, 4 MB at most) and subscribes to the feeds it lists that are not followed yet, in their folders. **Export** writes every subscription, with its folder, to `Documents\Holmlet\Feeds <date>.opml`.

When a site refuses access, slows requests down or sends a feed too large to read, the settings say so instead of reporting no feed.

## Fetching

A feed is fetched every 30 minutes by default; choose 15 minutes to a day for each feed. When the feed or the site asks to wait longer (RSS `ttl`, HTTP `Cache-Control`), Holmlet waits that long. Each failure in a row doubles the wait, up to a day, and a feed the site says is gone (HTTP 410) is no longer fetched until you resume it. Feeds added together drift apart over time, so they are not all fetched at once. Four are fetched at a time at most.

Each request sends what the last copy came with (`ETag`, `Last-Modified`), so a feed that has not changed costs the site one short "not modified" reply. Replies are capped at 5 MB, counted after decompression, and at 20 seconds. A feed moved for good keeps its new address. Nothing is fetched while the PC sleeps; on waking, Holmlet waits 20 seconds for the network before fetching what is overdue. The **Refresh** button fetches every feed, or one feed from its settings, at once.

At rest the fetching thread does not run at all: it sleeps until the next feed is due.

## Reading

The tool lists the articles of every feed, a folder or one feed, newest first and grouped by day, with unread ones in bold. Filter to unread or starred articles, or search the title, author and text of the articles in view (**/** goes to the search field, **Esc** clears it). New articles go in front when the list is at its top; otherwise a pill counts them and your place stays.

Enter or a click opens an article in the tool, **Esc** goes back to the list where you were. The article is shown without scripts, styles of its own, forms or frames, and tracking pixels are removed. Remote images are blocked until you choose **Show** for that article, or allow them for its feed in the settings. Links and attachments (a podcast's episode, say) open in your browser; **o** opens the article's page there.

Keys in the list: **j** and **k** (or the arrows) move, **Enter** reads, **o** opens in the browser, **m** marks read or unread, **s** stars. **Mark all as read** marks what the list showed; an article that arrived meanwhile stays unread.

## Closed notch, bar and notices

- An item of the closed row (off by default) shows the unread count, of all feeds or the folders you choose, or the latest headline, scrolling. A click opens the tool.
- A widget for Holmlet's bar shows the unread count and the two latest headlines. The count opens the tool in the panel above the bar; a headline opens the article there.
- A notice can announce new articles, for the feeds you choose (each feed's **Notices**, off by default) or for titles holding a keyword you set. One fetch gives one notice, the newest article in front; **Read**, **Mark as read** and **Open** act on it. A feed's first fetch, and an OPML import, give no notice.

## What it keeps and sends

- **On the PC:** `feeds.db`, in the app's data folder (`%APPDATA%\io.github.devohmycode.holmlet`, or the `data` folder next to the exe for the portable build; `~/Library/Application Support/io.github.devohmycode.holmlet` on a Mac). It holds your subscriptions and folders with their settings, what each feed's last fetch left (its title, site, icon address, `ETag`, `Last-Modified`, error), and the articles: title, author, dates, link, summary, content, attachment addresses, a plain-text copy for the search, and whether you read or starred them. The keywords for notices are kept with the other settings. `feeds.db` is not part of backups.
- **How long:** an article stays as long as its feed lists it. Once the feed drops it, it is removed after 60 days, or sooner past the 500 newest of its feed; starred articles are never removed. Unsubscribing removes the feed's articles at once. To remove everything, delete `feeds.db` (with `feeds.db-wal` and `feeds.db-shm` beside it) while Holmlet is closed.
- **Over the network:** only to the sites you subscribe to: the feeds' addresses (and where they redirect), with `Holmlet/<version>` as User-Agent; when you add an address, that address and the usual feed paths at its site's root. Remote images of an article are fetched by Holmlet itself, over https only, at most 5 MB each and only from the article you read, once you choose **Show** or allow them for the feed. Links you click open in your browser, which loads them itself. Nothing else is sent anywhere.
