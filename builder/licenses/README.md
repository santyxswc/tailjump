# License texts that a package does not carry

A release archive has the license files of every third-party crate that is compiled into the program, copied from the package that cargo downloaded. Some packages declare a license and carry no file with its text. If that license asks for the text to go with every copy, as MIT does, the text is kept here, taken from the repository of the crate at the commit that the package records in `.cargo_vcs_info.json`.

`builder/release.sh` uses a directory of this folder only for the crate and version in its name. It stops if the package starts to carry a file of its own, and if the directory is for a crate that is no longer a dependency. A new version of the crate therefore needs a new directory, and somebody who looks at the license again.

| Directory | Source | SHA-256 of the file |
| --- | --- | --- |
| `iced-x86-1.22.0` | [`LICENSE.txt`](https://github.com/icedland/iced/blob/cae65b1e90451f22c65f580d4acc752c8a486754/LICENSE.txt) at commit `cae65b1e90451f22c65f580d4acc752c8a486754`, which is also the tag `v1.22.0` | `93a47598376fd3f276b631e75149340087153c6ff1635a53c5790249e9124e2d` |
