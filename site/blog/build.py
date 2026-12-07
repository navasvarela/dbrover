#!/usr/bin/env python3
"""Renders the blog into a built site: each post in posts/<slug>.md becomes blog/<slug>.html,
and the posts together make blog/index.html and blog/feed.xml, all from the templates in
templates/. site/build.sh runs it after copying the site's media, which a post's preview image
must be among.

    site/blog/build.py SITE_DIR VERSION

A post starts with a front-matter block between two lines of `---`, one `key: value` per line,
and `#` starting a comment line:

    title      the post's title
    date       the day it's published, as YYYY-MM-DD; posts are listed newest first
    summary    a sentence or two for the blog's index, the feed and link previews
    author     who wrote it, as the byline, the page's author tags and its feed entry show it
    category   the small heading above the title, such as Design
    lede       the paragraph under the title
    image      optional: a PNG in the built site, such as media/hero-light-poster.png, shown
               when the post is linked from elsewhere; the brand's social preview otherwise
    image_alt  that picture's description, needed with image

The rest is CommonMark, rendered by comrak with raw HTML allowed, so figures are written as HTML
inside it. A line `<!-- include: NAME.svg -->` is replaced by that file from the post's own
folder, posts/<slug>/, so a diagram stays inline, where the site's CSS colours it for light and
dark, without hundreds of lines of SVG in the post's Markdown.
"""

import html
import re
import struct
import subprocess
import sys
from dataclasses import dataclass
from datetime import date
from pathlib import Path

BLOG = Path(__file__).resolve().parent
SITE_URL = "https://dbrover.org"
BLOG_URL = f"{SITE_URL}/blog/"

# Comrak 1.3.0 is what the Pages workflow installs. `--config-file none` keeps a comrak config in
# the home folder of whoever builds from changing the output, and `--syntax-highlighting none`
# keeps code blocks as plain text, which the site's CSS styles.
COMRAK = ["comrak", "--config-file", "none", "--unsafe", "--syntax-highlighting", "none"]

# A common estimate of how fast adults read on a screen. It only sets the "N minute read" line.
WORDS_PER_MINUTE = 230

DEFAULT_IMAGE = "assets/brand/social-preview.png"
DEFAULT_IMAGE_ALT = "DbRover's logo and name, with the words Browse and Query databases"

REQUIRED_FIELDS = ("title", "date", "summary", "author", "category", "lede")
OPTIONAL_FIELDS = ("image", "image_alt")
INCLUDE = re.compile(r"<!-- include: ([\w.-]+\.svg) -->")
TEMPLATE_KEY = re.compile(r"\{\{(\w+)\}\}")
PNG_SIGNATURE = b"\x89PNG\r\n\x1a\n"


class BuildError(Exception):
    pass


@dataclass(frozen=True)
class Picture:
    path: str
    alt: str
    width: int
    height: int


@dataclass(frozen=True)
class Post:
    slug: str
    title: str
    published: date
    summary: str
    author: str
    category: str
    lede: str
    picture: Picture
    body: str
    minutes: int

    @property
    def url(self) -> str:
        return f"{BLOG_URL}{self.slug}.html"


def main(argv: list[str]) -> int:
    if len(argv) != 3:
        print(f"usage: {argv[0]} SITE_DIR VERSION", file=sys.stderr)
        return 2
    site, version = Path(argv[1]), argv[2]
    try:
        posts = sorted(
            (read_post(path, site) for path in (BLOG / "posts").glob("*.md")),
            key=newest_first,
        )
        if not posts:
            raise BuildError("no posts in site/blog/posts")
        write_blog(site / "blog", posts, version)
    except BuildError as error:
        print(f"blog: {error}", file=sys.stderr)
        return 1
    return 0


def newest_first(post: Post) -> tuple[int, str]:
    # Posts of the same day keep a fixed order, by their file's name.
    return (-post.published.toordinal(), post.slug)


def read_post(path: Path, site: Path) -> Post:
    fields, markdown = split_front_matter(path)
    body = render_markdown(path, markdown)
    return Post(
        slug=path.stem,
        title=fields["title"],
        published=parse_date(path, fields["date"]),
        summary=fields["summary"],
        author=fields["author"],
        category=fields["category"],
        lede=fields["lede"],
        picture=read_picture(path, site, fields),
        body=include_diagrams(path, body),
        minutes=reading_minutes(body),
    )


def split_front_matter(path: Path) -> tuple[dict[str, str], str]:
    lines = path.read_text(encoding="utf-8").split("\n")
    if lines[0] != "---":
        raise BuildError(f"{path}: a post starts with a line of --- and its front matter")
    try:
        end = lines.index("---", 1)
    except ValueError:
        raise BuildError(f"{path}: the front matter has no closing line of ---") from None
    fields: dict[str, str] = {}
    for number, line in enumerate(lines[1:end], start=2):
        if not line.strip() or line.lstrip().startswith("#"):
            continue
        key, colon, value = line.partition(":")
        key = key.strip()
        if not colon or key not in REQUIRED_FIELDS + OPTIONAL_FIELDS:
            raise BuildError(f"{path}:{number}: expected `key: value` with a known key")
        fields[key] = value.strip()
    missing = [key for key in REQUIRED_FIELDS if not fields.get(key)]
    if missing:
        raise BuildError(f"{path}: the front matter needs {', '.join(missing)}")
    return fields, "\n".join(lines[end + 1 :])


def parse_date(path: Path, text: str) -> date:
    try:
        return date.fromisoformat(text)
    except ValueError:
        raise BuildError(f"{path}: date {text!r} isn't YYYY-MM-DD") from None


def read_picture(path: Path, site: Path, fields: dict[str, str]) -> Picture:
    image = fields.get("image", "")
    if not image:
        width, height = png_size(path, site / DEFAULT_IMAGE)
        return Picture(DEFAULT_IMAGE, DEFAULT_IMAGE_ALT, width, height)
    if not fields.get("image_alt"):
        raise BuildError(f"{path}: image needs an image_alt describing it")
    width, height = png_size(path, site / image)
    return Picture(image, fields["image_alt"], width, height)


def png_size(post: Path, image: Path) -> tuple[int, int]:
    """Reads a PNG's size from its header: link previews lay a picture out before fetching it."""
    try:
        header = image.read_bytes()[:24]
    except OSError as error:
        raise BuildError(f"{post}: can't read its image: {error}") from None
    if header[:8] != PNG_SIGNATURE:
        raise BuildError(f"{post}: its image {image} isn't a PNG")
    width, height = struct.unpack(">II", header[16:24])
    return width, height


def render_markdown(path: Path, markdown: str) -> str:
    try:
        result = subprocess.run(
            COMRAK, input=markdown, capture_output=True, text=True, encoding="utf-8", check=False
        )
    except FileNotFoundError:
        raise BuildError("comrak isn't installed (see docs/testing.md)") from None
    if result.returncode != 0:
        raise BuildError(f"{path}: comrak failed: {result.stderr.strip()}")
    return result.stdout


def include_diagrams(path: Path, body: str) -> str:
    def diagram(match: re.Match[str]) -> str:
        svg = path.with_suffix("") / match.group(1)
        try:
            return svg.read_text(encoding="utf-8").strip()
        except OSError as error:
            raise BuildError(f"{path}: can't include {svg}: {error}") from None

    return INCLUDE.sub(diagram, body)


def reading_minutes(body: str) -> int:
    words = len(re.sub(r"<[^>]*>", " ", body).split())
    return max(1, round(words / WORDS_PER_MINUTE))


def write_blog(out: Path, posts: list[Post], version: str) -> None:
    out.mkdir(parents=True, exist_ok=True)
    for post in posts:
        page = fill("post.html", post_values(post) | {"version": version})
        (out / f"{post.slug}.html").write_text(page, encoding="utf-8")
    entries = "\n".join(fill("index-entry.html", post_values(post)).rstrip() for post in posts)
    (out / "index.html").write_text(fill("index.html", {"posts": entries}), encoding="utf-8")
    feed_entries = "\n".join(fill("feed-entry.xml", feed_values(post)).rstrip() for post in posts)
    feed = fill("feed.xml", {"updated": atom_time(posts[0].published), "entries": feed_entries})
    (out / "feed.xml").write_text(feed, encoding="utf-8")


def post_values(post: Post) -> dict[str, str]:
    """The values a post's page and its index entry are filled with, escaped for HTML except the
    body, which comrak wrote."""
    escaped = {
        "slug": post.slug,
        "url": post.url,
        "title": post.title,
        "summary": post.summary,
        "category": post.category,
        "lede": post.lede,
        "date": post.published.isoformat(),
        "date_text": human_date(post.published),
        "minutes": str(post.minutes),
        "image_url": f"{SITE_URL}/{post.picture.path}",
        "image_width": str(post.picture.width),
        "image_height": str(post.picture.height),
        "image_alt": post.picture.alt,
        "author": post.author,
    }
    values = {key: escape(value) for key, value in escaped.items()}
    values["body"] = post.body
    return values


def feed_values(post: Post) -> dict[str, str]:
    return {
        "title": escape(post.title),
        "url": escape(post.url),
        "published": atom_time(post.published),
        "summary": escape(post.summary),
        "author": escape(post.author),
    }


def escape(text: str) -> str:
    """Escapes text for HTML or XML, in an element or in an attribute, which the templates always
    quote with double quotes, so an apostrophe is left as it is."""
    return html.escape(text, quote=False).replace('"', "&quot;")


def human_date(day: date) -> str:
    return f"{day.day} {day.strftime('%B')} {day.year}"


def atom_time(day: date) -> str:
    return f"{day.isoformat()}T00:00:00Z"


def fill(template_name: str, values: dict[str, str]) -> str:
    """Fills a template's {{key}}s in one pass, so text put in, such as a post's body, is never
    itself searched for keys."""
    template = (BLOG / "templates" / template_name).read_text(encoding="utf-8")

    def value(match: re.Match[str]) -> str:
        key = match.group(1)
        if key not in values:
            raise BuildError(f"templates/{template_name}: no value for {{{{{key}}}}}")
        return values[key]

    return TEMPLATE_KEY.sub(value, template)


if __name__ == "__main__":
    sys.exit(main(sys.argv))
