---
title: Meet DbRover: a calm, fast window onto your data
date: 2026-12-04
summary: What DbRover is, who it's for, and what you can do with it, in plain words: look at your data, ask it questions, turn the answers into reports and charts, share them, and let an AI assistant read it safely.
author: Juan Miguel Salamanca
category: Introducing DbRover
lede: What DbRover is, who it's for, and what you can do with it, in plain words, with pictures.
image: media/hero-light-poster.png
image_alt: DbRover's window: a shop's tables in the explorer, a query, and its open orders in a grid
---

Almost every business keeps its information in a **database**: the orders and the customers who
placed them, the stock on the shelves, the readings a battery sends every minute. A database is a
little like a set of very large, very tidy spreadsheets that a program looks after for you, so
that thousands of people and programs can read and change them at once without stepping on each
other.

DbRover is a free app for your computer that opens those databases and lets you **look around**,
**ask questions**, turn the answers into **reports and charts**, **share** them, and let an **AI
assistant** help you, only as far as you allow. It runs on macOS, Windows and Linux, it's open
source, and there's no account to make.

## Who it's for

DbRover is built for the people who work with data every day: developers, data analysts, the
engineers who look after the databases. But it's also meant for anyone who sometimes needs an
answer that lives in one:

- an operations lead who needs this month's sales by category, as a spreadsheet;
- someone in support looking up the order a customer is asking about;
- a founder checking how many people signed up this week;
- a student learning SQL, who wants to see every answer straight away.

It speaks to a long list of databases, from the ones that run on your own laptop to the ones that
run in the cloud: PostgreSQL, MySQL, SQLite, SQL Server, MongoDB, Redis, BigQuery, Snowflake and
[many more](../#databases-title). Whichever one your data is in, the window looks and works the
same.

<!-- Each pin is placed over the hero poster by hand, as a share of its width (--x) and height
     (--y). Re-check them whenever site/clips.sh records the poster again. -->
<figure class="bleed">
  <div class="window annotated">
    <picture>
      <source srcset="../media/hero-light-poster.png" media="(prefers-color-scheme: light)">
      <img src="../media/hero-dark-poster.png" width="1440" height="1012"
           alt="DbRover's window: a shop's tables listed on the left, a query at the top right, and the shop's open orders in a table under it">
    </picture>
    <span class="pin" style="--x: 13%; --y: 6.6%" aria-hidden="true">1</span>
    <span class="pin" style="--x: 44%; --y: 22%" aria-hidden="true">2</span>
    <span class="pin" style="--x: 78%; --y: 56%" aria-hidden="true">3</span>
    <span class="pin" style="--x: 96%; --y: 38.5%" aria-hidden="true">4</span>
  </div>
  <figcaption>A first look: a small shop's database, open in DbRover.</figcaption>
</figure>

<div class="legend">

1. **The explorer** lists your databases and, under each, what's inside: here a shop with its
   customers, orders and products.
2. **The console** is where you ask a question. This one asks for the shop's orders.
3. **The answer** comes back as a table you can scroll, sort and filter. Here it shows only the
   open orders, newest first.
4. **Chart** draws the same answer as a picture, and **Export…** saves it as a file to send.

</div>

<div class="note">

**A few words you'll meet.** A **table** is one of those tidy spreadsheets: rows of things
(orders, say) and columns of facts about them (when, how much, for whom). A **query** is a
question put to the database. **SQL** is the language most databases understand questions in.
And a **data source** is DbRover's name for one database you've told it how to reach.

</div>

## Look at your data

Open a data source in the explorer and its tables appear, like folders in a file browser. Click
one and its rows fill the screen. They arrive a few hundred at a time as you scroll, so even a
table of millions of rows shows up at once, and DbRover stays quick while it does.

From there you can sort by any column, filter to the rows you care about, and, when the table is
too big to look through by eye, tick **In the database** so the database itself sorts and filters
every row, not only the ones on screen. Where an order points at the customer who placed it, a
click follows it there.

You can change things here too, carefully: edit a cell, add or delete a row, and nothing is saved
until you press **Submit**. Until then, every change is marked, and **Revert** puts it all back.

<figure>
  <div class="window">
    <picture>
      <source srcset="../media/grid-changes-light.webp" media="(prefers-color-scheme: light)">
      <img src="../media/grid-changes-dark.webp" width="1400" height="755" loading="lazy"
           alt="A table of customers with one email changed, one row marked for deletion and one new row, all waiting to be submitted">
    </picture>
  </div>
  <figcaption>Three changes waiting: an email edited, a row to delete and a new one. Nothing
    reaches the database until they're submitted.</figcaption>
</figure>

To see how the tables fit together, DbRover can draw them as a diagram: each table a box, and a
line from each order to its customer, from each order line to its order and its product.

<figure>
  <div class="window">
    <picture>
      <source srcset="../media/er-diagram-light.webp" media="(prefers-color-scheme: light)">
      <img src="../media/er-diagram-dark.webp" width="1400" height="604" loading="lazy"
           alt="The shop's tables as boxes, with lines from orders to customers, and from order items to orders and products">
    </picture>
  </div>
  <figcaption>The shop's tables as a diagram, laid out for you.</figcaption>
</figure>

## Ask it questions

There are two ways to ask, and the first needs no SQL at all.

### Search for a value

A customer writes in with an order number and nothing else. Right-click the database, choose
**Search data…**, type the number, and DbRover looks for it in every table and column where it
could be, then opens each match on its row.

<figure class="bleed">
  <div class="window">
    <img src="../manual/images/data-search.png" width="2360" height="1480" loading="lazy"
         alt="Search data looking for “an” across the shop, finding a customer's name, five cancelled orders and a product">
  </div>
  <figcaption>Searching the whole shop at once: a customer, five orders and a product hold the
    text searched for, each a click from its row.</figcaption>
</figure>

### Ask in SQL, with help

For everything else there's SQL, the language databases understand. It reads more like English
than you might expect:

```sql
SELECT name, city FROM customers WHERE country = 'ES';
```

“Show me the name and city of every customer in Spain.” DbRover helps you write it: it suggests
table and column names as you type, underlines a mistake before you run it, and explains what's
wrong in a sentence, the way a spell checker would. Run it, and the answer appears underneath in
the same table as before.

<figure>
  <div class="window">
    <picture>
      <source srcset="../media/problems-light.webp" media="(prefers-color-scheme: light)">
      <img src="../media/problems-dark.webp" width="1400" height="462" loading="lazy"
           alt="A query with a wavy underline under = NULL, explained as never true, with IS NULL suggested instead">
    </picture>
  </div>
  <figcaption>A classic slip, caught as it's typed: <code>= NULL</code> is never true, and
    DbRover says to write <code>IS NULL</code>.</figcaption>
</figure>

## Turn the answer into a chart or a report

Every answer can be a chart. Click **Chart**, beside **Grid**, and the same rows are drawn as
bars, lines or points. Sort or filter the rows and the chart follows; nothing is asked of the
database again.

<figure>
  <div class="window">
    <picture>
      <source srcset="../media/chart-light.webp" media="(prefers-color-scheme: light)">
      <img src="../media/chart-dark.webp" width="1400" height="755" loading="lazy"
           alt="Revenue by month, drawn as bars">
    </picture>
  </div>
  <figcaption>A month-by-month answer, drawn as bars with one click.</figcaption>
</figure>

Some questions come back every month: last month's sales by category, this week's sign-ups. A
**report** saves that question once, with blanks to fill in, such as *since* and *until*. Each
time, you fill in the dates, press **Run**, and DbRover writes the files you asked for, such as an
Excel workbook, a CSV file and a chart, with the columns named and the numbers formatted the way
you chose once.

A report can read from several databases at once, say the shop's orders and the warehouse's
stock, and put them together in one file. It remembers every run, so you can see how long each
one took, and it can run on a schedule without you, from a command line.

<figure class="bleed">
  <div class="window">
    <img src="../manual/images/report-page.png" width="2360" height="1480" loading="lazy"
         alt="A report called Sales by category, with since and until dates filled in, the three files it writes (an Excel workbook, a CSV file and a chart), and its past runs">
  </div>
  <figcaption>A report: two dates to fill in on the right, the three files it writes under them,
    and its past runs below.</figcaption>
</figure>

## Share it

An answer is most useful in someone else's hands, so every one of them can leave DbRover as a
file:

<ol class="flow bleed" aria-label="From a question to a file you can share">
  <li><strong>Ask</strong>A search, a query, or a report you saved.</li>
  <li><strong>See</strong>The answer as a table, or as a chart.</li>
  <li><strong>Save</strong>As Excel, CSV, JSON, Markdown and more, or the chart as a picture.</li>
  <li><strong>Send</strong>Attach it, paste it, or drop it in a shared folder.</li>
</ol>

Teams can share more than answers. **File › Export data sources…** writes the list of databases,
grouped as you grouped them, to one file a colleague can import, so they're set up in a minute.
Passwords never travel with it: each person's stay in their own computer's keychain.

## Stay safe where it matters

Some databases are for trying things out; others run the business. DbRover lets you say which is
which. Each data source has a colour, shown on everything that touches it, so the one marked red
for “live” is hard to mistake. And each has a **safety level**:

- **Normal** asks before a change that would touch every row of a table, the kind that's usually
  a slip.
- **Careful** asks before every change, naming the database it's about to change.
- **Read-only** refuses changes altogether, and on PostgreSQL, MySQL, SQLite and several others
  the database itself is told to refuse them too.

<figure>
  <div class="window">
    <picture>
      <source srcset="../media/careful-confirmation-light.webp" media="(prefers-color-scheme: light)">
      <img src="../media/careful-confirmation-dark.webp" width="1400" height="653" loading="lazy"
           alt="A careful data source asking whether to run a change on the shop before it runs">
    </picture>
  </div>
  <figcaption>A careful data source checks with you before a change runs.</figcaption>
</figure>

Everything that runs is kept in a history you can search later: what ran, when, and from where,
whether a console, the table's edits, a dialog or an assistant.

## Let an AI assistant read it, safely

AI assistants are good at turning a question like “which products sold best last month?” into
SQL, and at explaining what came back. To do that, they need to reach the data. DbRover lets them
in through **MCP**, the Model Context Protocol: a common way for assistants such as Claude Desktop
or Cursor to use tools on your computer. DbRover offers the assistant a handful of tools, such as
listing tables and running a query, and checks every request before it goes anywhere:

<ol class="flow bleed" aria-label="How an assistant's question reaches your data">
  <li><strong>The assistant asks</strong>“How many orders are still open?”, written as a
    query.</li>
  <li class="check"><strong>DbRover checks</strong>
    <ul>
      <li>Is this project open to assistants?</li>
      <li>Does the query only read?</li>
      <li>Within the row and time limits?</li>
    </ul>
  </li>
  <li><strong>The database answers</strong>In its own read-only mode, or as a login that may only
    read, so even a sneaky query can't change a thing.</li>
  <li><strong>You can see it</strong>In the history, marked as coming from the assistant.</li>
</ol>

It's all off until you switch it on, one **project** (a group of data sources) at a time, and an
assistant only reads until you allow more. You choose how many rows one answer may hold, how long
a query may run, and which parts of the database it may see. Should you ever let an assistant
make changes, you decide which kinds, project by project.

<figure>
  <div class="window">
    <picture>
      <source srcset="../media/project-settings-light.webp" media="(prefers-color-scheme: light)">
      <img src="../media/project-settings-dark.webp" width="1234" height="911" loading="lazy"
           alt="A project's settings: assistants allowed, with read and write ticked, a row limit of 500 and a statement timeout of 30 seconds">
    </picture>
  </div>
  <figcaption>A project's settings: what an assistant may do, how many rows it gets, and for how
    long a query may run.</figcaption>
</figure>

<figure class="bleed">
  <div class="window">
    <img src="../manual/images/history-mcp.png" width="2360" height="1480" loading="lazy"
         alt="The shop's history: three statements marked MCP, run by an assistant, and one run from a console">
  </div>
  <figcaption>The history keeps the assistant's questions beside your own, each marked
    <strong>MCP</strong>.</figcaption>
</figure>

## Try it

DbRover is free and open source, for macOS, Windows and Linux. Download it, add a data source,
and look around: the [manual](../manual/) walks through each step, and [a second
post](how-dbrover-is-built.html) shows how it's built inside.
