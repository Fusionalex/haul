---
description: >-
  Open DLC containers, the encrypted link lists of JDownloader and link sites, in Haul: what arrives, what leaves your server, and what to do when one does not open.
---

# DLC containers

A `.dlc` file is an encrypted list of links, made by JDownloader or a link site. In the **link grabber**, click
*Open DLC container* and choose one or several, or drop them on the field for the links.

- Each package in a container becomes a package in Haul, with its name and its archive passwords.
- The password, the proxy and *Start right away* are taken from the form.
- Package name and target folder in the form do not count; change them on the package afterwards.

Programs send containers with [`POST /api/links/dlc`](api.md#dlc-containers).

## What leaves your server

Only JDownloader's service can open the key of a container, so Haul asks `service.jdownloader.org` for it, as
JDownloader and pyLoad do. It sends the container's encrypted key (the last 88 characters of the file). The
links are decrypted on your server and are not sent. The request does not go through a
[proxy profile](proxies.md), not even with one chosen for the package.

## When it does not work

- **This is not a DLC container, or it is damaged**: download the file again. Some sites answer with a web
  page instead of the file.
- **Too many DLC containers in a short time**: the service limits how many keys it hands out. Wait a few minutes.
- **JDownloader's service does not answer**: Haul's server has to reach `service.jdownloader.org` over HTTPS.
- With several files, Haul shows which were added. A damaged one does not stop the others; when the service itself
  refuses or does not answer, the rest is skipped. *Try the rest again* sends only the ones that were not added.
- Links that are not `http` or `https` are left out.
- CCF and RSDF, the older container formats, are not supported.
