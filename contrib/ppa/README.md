# Build and push to PPA

## Create the PPA for Ubuntu focal and newer

- Go to https://launchpad.net
- Create an account
- Create PPA
- Go to "Change detail" page for Hurl package and select "AMD x86-64 (amd64)" and "ARM ARMv8 (arm64)"
- Add your GPG Public key to https://keyserver.ubuntu.com/#submitKey
- Add your GPG public key to your PPA

```
########## gpg memo ##########

# create gpg key with (1) RSA and RSA (default), 4096 bits and launchpad mail
gpg --full-generate-key

# get <gpg_secretid>
read -e -i "" -p "Gpg mail: " mail
gpg_secretid=$(gpg --list-secret-keys --with-colons "${mail}" | grep -m1 ^fpr | tr -d 'fpr:')

# send your key to ubuntu's key server
gpg --keyserver hkps://keyserver.ubuntu.com --send-keys "${gpg_secretid}"

# connect to launchpad, go to OpenPGP keys, then add the fingerprint
gpg --fingerprint "${gpg_secretid}" | grep "^ " | sed "s/ *//g"

# export public and private key
gpg --armor --export "${gpg_secretid}" > /tmp/mypublickey.asc
gpg --armor --export-secret-keys "${gpg_secretid}" > /tmp/myprivatekey.asc

# import public and private key
gpg --import /tmp/mypublickey.asc
gpg --import /tmp/myprivatekey.asc

```

## Set versions and certs

```
clear

# Choose Hurl version and Ubuntu codename
read -e -i "" -p "Hurl version: " hurl_version
read -e -i "" -p "Ubuntu codename: " codename
read -e -i "" -p "Gpg mail: " mail
read -s -p "Gpg passphrase: " passphrase

# Export gpg key
mkdir -m 777 -p /tmp/gpg
gpg_secretid=$(gpg --list-secret-keys --with-colons "${mail}" | grep -m1 ^fpr | tr -d 'fpr:')
gpg --batch --passphrase "${passphrase}" --pinentry-mode loopback --armor --export "${gpg_secretid}" > /tmp/gpg/mypublickey.asc
gpg --batch --passphrase "${passphrase}" --pinentry-mode loopback --armor --export-secret-keys "${gpg_secretid}" > /tmp/gpg/myprivatekey.asc
```

## Run ubuntu container

```
clear
docker run -it --rm --env gpg_secretid="${gpg_secretid}" --env hurl_version="${hurl_version}" --env codename="${codename}" --env passphrase="${passphrase}" --env date="$(date -u "+%a, %d %b %Y %H:%M:%S")" --volume "/tmp/gpg:/tmp/gpg" ubuntu:"${codename}" bash
```

## Create PPA packaging

```
# Install user prerequisites and build dependencies
export DEBIAN_FRONTEND=noninteractive
export LANG=C.UTF-8
export LC_ALL=C.UTF-8
apt update
apt install -y -qq gpg git curl wget vim xz-utils gettext moreutils pv && \
apt install -y -qq pkg-config gcc libclang-dev curl libxml2-dev libssl-dev devscripts debhelper

# Import GPG key into container
export GPG_TTY=$(tty)
gpg --batch --passphrase "${passphrase}" --pinentry-mode loopback --import /tmp/gpg/mypublickey.asc
gpg --batch --passphrase "${passphrase}" --pinentry-mode loopback --import /tmp/gpg/myprivatekey.asc

# Clone Hurl
rm -fr /tmp/ppa || true
git clone --depth 1 https://github.com/Orange-OpenSource/hurl.git --branch "${hurl_version}" /tmp/ppa/hurl-"${hurl_version}"
cd /tmp/ppa/hurl-"${hurl_version}"

# Get debian conf from master
git clone --depth 1 https://github.com/Orange-OpenSource/hurl.git /tmp/ppa/hurl-ppa
cp -r ../hurl-ppa/contrib/ppa/debian .

# Minimize repo
rm -fr .github \
       .git \
       rustfmt.toml \
       ruff.toml \
       art \
       contrib \
       integration \
       RELEASING.md \
       README.md \
       CONTRIBUTING.md
while read -r dir ; do
    rm -fr $dir
done < <(find bin -mindepth 1 -type d | grep -Ev "bin/release|bin/docs")
while read -r file ; do
    rm -fr $file
done < <(find bin -type f | grep -Ev "man\.sh|release\.sh|build_man\.py")
while read -r dir ; do
    rm -fr $dir
done < <(find docs -mindepth 1 -type d | grep -v "docs/manual")
while read -r file ; do
    rm -fr $file
done < <(find docs -type f | grep -Ev "manual/")

# Create minimized offline rust and cargo installer (because ppa workers do not have internet)
rust_version=$(grep '^rust-version' packages/hurl/Cargo.toml | cut -f2 -d'"')
for arch in x86_64 aarch64 ; do
package="rust-${rust_version}-${arch}-unknown-linux-gnu"
packagelight="${package}-light"
wget "https://static.rust-lang.org/dist/${package}.tar.xz"
xz -T0 -vd "${package}.tar.xz"
tar -x -f "${package}.tar"
dirs_to_delete=$(find "${package}" -type d | cut --delimiter "/" --field 1,2 | grep "/" | grep -Ev  "/cargo$|/rust-std-${arch}-unknown-linux-gnu$|/rustc$" | sort -u | tr '\n' ' ')
rm -fr $dirs_to_delete
grep -E "^cargo$|^rust-std-${arch}-unknown-linux-gnu$|^rustc$" "${package}/components" | sponge "${package}/components"
mv "${package}" "${packagelight}"
tar -c -f - "${packagelight}" | pv > "${packagelight}.tar"
xz -T0 -9 -v "${packagelight}.tar"
rm -fr "${package}.tar" "${packagelight}"
done

# Install rust and cargo
arch=$(uname -m)
package="rust-${rust_version}-${arch}-unknown-linux-gnu"
packagelight="${package}-light"
tar -x -f "${packagelight}".tar.xz
./"${packagelight}"/install.sh --destdir=/tmp/rust --disable-ldconfig
export PATH="/tmp/rust/usr/local/bin:$PATH"
rustc --version
cargo --version
rm -fr "${packagelight}"

# Create vendor.tar.xz (offline cargo deps)
cargo vendor
tar -p -c -J -f - vendor | pv > vendor.tar.xz
rm -rf vendor

# Create debian/cargo-checksum.json
cargo package --package hurl
sum=$(sha256sum target/package/hurl-"${hurl_version}".crate | cut -d' ' -f1 | tr -d ' ')
echo "{\"package\": \"${sum}\",\"files\": {}}" > debian/cargo-checksum.json
cat debian/cargo-checksum.json
rm -fr target

# Create debian/cargo_home/config and update .cargo/config
mkdir -p debian/cargo_home
cp Cargo.toml debian/cargo_home/config
{
cat .cargo/config.toml
echo
cat debian/cargo.config
} > .cargo/config

# Create debian/changelog
envsubst < debian/changelog.template > debian/changelog
cat debian/changelog

# Fix debian/control for Ubuntu <24
ubuntu_major_version=$(cat /etc/lsb-release | grep DISTRIB_RELEASE | cut -d'=' -f2 | cut -d'.' -f1)
if [[ $ubuntu_major_version -lt 24 ]] ; then
    sed -i "s/pkgconf/pkg-config/g" debian/control
fi

# Create deb package source
hurl_long_version=$(head -1 debian/changelog | cut -d'(' -f2 | cut -d')' -f1 | rev | cut -d'-' -f2- | rev)
cd ..
tar --exclude="hurl-${hurl_version}/debian" -c -z -f - "hurl-${hurl_version}" | pv > "hurl_${hurl_long_version}.orig.tar.gz"
cd "hurl-${hurl_version}"
lintian -i -E --profile ubuntu --display-experimental --suppress-tags source-is-missing,build-depends-on-build-essential-package-without-using-version
yes | debuild -S -sa -k"${gpg_secretid}" -p"gpg --batch --passphrase ${passphrase} --pinentry-mode loopback"

# Verify deb package source
ls -l ../hurl_*

```

## Push to PPA

```
cd ..
dput ppa:orangeopensource/hurl hurl_*_source.changes

```

## Clean debuild packages

```
rm -fr hurl_"${hurl_version}"*

```

# Test Hurl from published PPA

## Choose Hurl version and Ubuntu codename

```shell
echo -n "hurl_version=" && read -r hurl_version
echo -n "Ubuntu codename=" && read -r codename
docker run -it --rm --env hurl_version="${hurl_version}" --env codename="${codename}" --volume "/tmp:/tmp" "ubuntu:${codename}" bash

```

## Install Hurl
```
export DEBIAN_FRONTEND=noninteractive
yes | unminimize
# apt-key adv --keyserver keyserver.ubuntu.com --recv-keys 1550DC447B95F03B
apt install -y git sudo man-db curl software-properties-common && \
    apt-add-repository -y ppa:orangeopensource/hurl && \
    apt list --all-versions hurl && \
    apt install -y hurl="${hurl_version}"*
```


## Check Hurl installed version

```
hurl --version
hurlfmt --version
man hurl | head -1
man hurlfmt | head -1
```

## Run Hurl from STDIN

```
echo -e "GET https://hurl.dev\n\nHTTP 200" | hurl --test --color
```

## Run  Hurl from FILE

```
echo -e "GET https://hurl.dev\n\nHTTP 200" > /tmp/test.hurl
hurl --test --color /tmp/test.hurl
```

# Build libxml2

If you want to build another version of libxml2 on ubuntu:

```
minimum_version="2.9.11"
libxml2_installed_version=$(apt list --installed 2>/dev/null | grep libxml2 | cut --delimiter ' ' --field 2 | cut --delimiter '+' --field 1)
if dpkg --compare-versions "${libxml2_installed_version}" ge "${minimum_version}" ; then
    echo "ok"
else
    tar xf libxml2-"${minimum_version}".tar.gz
    cd libxml2-"${minimum_version}"
    ./configure --prefix=/opt/libxml2-"${minimum_version}" --with-zlib
    make -j$(nproc)
    make install
    export PKG_CONFIG_PATH=/opt/libxml2-"${minimum_version}"/lib/pkgconfig:$PKG_CONFIG_PATH
    export LD_LIBRARY_PATH=/opt/libxml2-"${minimum_version}"/lib:$LD_LIBRARY_PATH
    export PATH=/opt/libxml2-"${minimum_version}"/bin:$PATH
fi
```

