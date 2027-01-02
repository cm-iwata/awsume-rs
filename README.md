<div align="center">

# awsume-rs

**Switch AWS profiles and assume roles in your current shell, with no Python required.**

A Rust reimplementation of [awsume](https://github.com/trek10inc/awsume).

awsume is a wonderful tool, and I relied on it for many years. Sadly, it is no longer actively maintained.

My own work called for a few things it lacked, such as [`credential_process` bug fixes](https://github.com/trek10inc/awsume/pull/307),the ability to easily restrict permissions to [ReadOnlyAccess](https://docs.aws.amazon.com/aws-managed-policy/latest/reference/ReadOnlyAccess.html) and SOCKS proxy support. I considered forking it, but a single binary that does not depend on Python is much more convenient, so I decided to build an alternative in Rust.


[![License: MIT](https://img.shields.io/badge/license-MIT-blue)](LICENSE)
![Rust 1.88+](https://img.shields.io/badge/rust-1.88%2B-orange?logo=rust)
![Shells: bash | zsh](https://img.shields.io/badge/shell-bash%20%7C%20zsh-4EAA25?logo=gnubash&logoColor=white)
![Platforms: macOS | Linux](https://img.shields.io/badge/platform-macOS%20%7C%20Linux-lightgrey)

[Installation](#installation) 
[Usage](#usage) 
[Configuration](#configuration) 

<img src="docs/awsume-rs.gif" alt="Switching AWS profiles with awsume-rs" width="800">

</div>

---

```console
$ awsume-rs prod
Enter MFA token for arn:aws:iam::999999999999:mfa/alice: 123456

$ aws sts get-caller-identity --query Account --output text
222222222222
```

awsume-rs reads your existing `~/.aws/config` and `~/.aws/credentials`, obtains the credentials for a profile, and exports them to your current shell. The AWS CLI, SDKs, Terraform, and anything else that reads the standard AWS environment variables can then use them.

## Installation

### 1. Install the binaries

Use either of the following methods. Both install two binaries, `awsume-rs` and `awsume-rs-configure`.

#### Download a prebuilt binary

Download the archive for your OS and CPU from the [releases page](https://github.com/cm-iwata/awsume-rs/releases) and extract it. Then, in the directory that contains the extracted binaries, copy them to a directory in your `PATH`, such as `/usr/local/bin`:

```sh
sudo mkdir -p /usr/local/bin
sudo install -m 755 awsume-rs awsume-rs-configure /usr/local/bin/
```

On macOS, if Gatekeeper blocks binaries downloaded with a browser, remove the quarantine attribute:

```sh
sudo xattr -d com.apple.quarantine /usr/local/bin/awsume-rs /usr/local/bin/awsume-rs-configure
```

#### Build with Cargo

You need [Rust](https://www.rust-lang.org/tools/install) 1.88 or later and a C compiler.

```sh
cargo install --locked awsume-rs
```

This installs the binaries into Cargo's bin directory, usually `~/.cargo/bin`. Make sure that directory is in your `PATH`.

### 2. Set up your shell

```sh
awsume-rs-configure
```



<img src="docs/awsume-rs-configure.gif" alt="Setup your shell for use awsume-rs" width="800" />

The setup command asks for your shell and a script directory, then shows every change **before** making it. It installs a shell script and adds a short block to `~/.bash_profile` or `~/.zshrc`. If the directory is not writable, it uses `sudo` to install the script.

Reload your profile as instructed, or open a new terminal, and you are ready to go.

<details>
<summary><b>Why is shell setup needed?</b></summary>

<br>

A program cannot change the environment variables of the shell that started it. The setup therefore defines `awsume-rs` as an alias that sources a small script. The script runs the binary and exports the result to your current shell.

To set it up by hand, copy [`awsume.bash`](shell_scripts/awsume.bash) or [`awsume.zsh`](shell_scripts/awsume.zsh) somewhere and add these lines to your shell profile:

```sh
source /path/to/awsume.zsh
alias awsume-rs='source /path/to/awsume.zsh'
```

</details>

## Usage

| Command | What it does |
| --- | --- |
| `awsume-rs <profile>` | Switch to a profile |
| `awsume-rs <profile> --read-only` | Assume a role with read-only access |
| `awsume-rs <profile> --mfa-token 123456` | Pass the MFA token instead of being prompted |
| `awsume-rs <profile> --role-duration 1800` | Set how long the role session lasts, in seconds |
| `awsume-rs <profile> --proxy <url>` | Reach STS through a proxy |
| `awsume-rs <profile> -s` | Switch, and also print the `export` commands |
| `awsume-rs -l` | List profiles |
| `awsume-rs -u` | Clear the AWS environment variables |

Run `awsume-rs --help` for the full list of options.

> [!WARNING]
> `-s` prints your secret credentials to the terminal. Be careful when sharing your screen or logs.

### List profiles

```console
$ awsume-rs -l
Listing...

============================AWS Profiles=============================
PROFILE  TYPE  SOURCE   MFA?  REGION          PARTITION  ACCOUNT
default  User  None     No    us-east-1       ?          Unavailable
dev      Role  default  Yes   us-east-1       aws        111111111111
prod     Role  dev      No    ap-northeast-1  aws        222222222222
vault    User  None     No    us-west-2       ?          Unavailable
```

### Read-only access

```sh
awsume-rs prod --read-only
```

This passes the AWS managed `ReadOnlyAccess` policy as a session policy, so the session can only do what **both** the role and that policy allow. The profile must have a `role_arn`.

### Role session duration

```sh
awsume-rs prod --role-duration 1800
```

This sets how long the role session lasts, from 900 to 43200 seconds (12 hours), and overrides `duration_seconds` in the profile. If neither is set, the session lasts 1 hour. The profile must have a `role_arn`. In a role chain, the option applies only to the final role.

AWS rejects a duration longer than the role's maximum session duration, or longer than 3600 seconds (1 hour) when one role assumes another.

### Proxies

```sh
awsume-rs prod --proxy socks5h://localhost:1080
```

| Scheme | Proxy type |
| --- | --- |
| `socks5://`, `socks://` | SOCKS5, with DNS resolved locally |
| `socks5h://` | SOCKS5, with DNS resolved by the proxy |
| `http://`, `https://` | HTTP CONNECT |

Without `--proxy`, awsume-rs uses `ALL_PROXY` or `HTTPS_PROXY` if set. To authenticate, use `scheme://user:password@host:port`.

The `--proxy` option applies only to the STS calls made by awsume-rs, not to commands you run afterwards.

## Configuration

awsume-rs uses the standard AWS files, so existing profiles need no conversion. For example, in `~/.aws/config`:

```ini
[default]
region = us-east-1

# Assume a role with MFA
[profile dev]
role_arn       = arn:aws:iam::111111111111:role/Developer
source_profile = default
mfa_serial     = arn:aws:iam::999999999999:mfa/alice

# Chain from one role to another
[profile prod]
role_arn       = arn:aws:iam::222222222222:role/Admin
source_profile = dev
region         = ap-northeast-1

# Get credentials from an external command
[profile vault]
credential_process = my-credential-helper --profile vault
region             = us-west-2
```

Role profiles can also set `external_id`, `role_session_name`, and `duration_seconds`.

To read the files from other locations, set `AWS_CONFIG_FILE` and `AWS_SHARED_CREDENTIALS_FILE`.

<details>
<summary><b>Environment variables set by awsume-rs</b></summary>

<br>

| Variable | Value |
| --- | --- |
| `AWS_ACCESS_KEY_ID` | Access key ID |
| `AWS_SECRET_ACCESS_KEY` | Secret access key |
| `AWS_SESSION_TOKEN` | Session token, if any |
| `AWS_REGION`, `AWS_DEFAULT_REGION` | Region, if configured |
| `AWSUME_PROFILE` | Name of the active profile |
| `AWSUME_EXPIRATION` | When the credentials expire, if known |
| `AWSUME_COMMAND` | Arguments of the last switch |

Switching profiles or running `awsume-rs -u` also clears `AWS_PROFILE` and `AWS_DEFAULT_PROFILE`.

</details>


## Acknowledgements

Many thanks to [Trek10](https://github.com/trek10inc) and everyone who contributed to the original [awsume](https://github.com/trek10inc/awsume).

## License

Released under the [MIT License](LICENSE). awsume, on which this project is based, is also MIT licensed, and its copyright notice is included.
