GET https://localhost:8001/hello
HTTP 200
[Asserts]
certificate "Subject" replace " = " "=" replace ";" ", " == "C=US, ST=Denial, L=Springfield, O=Dis, CN=localhost"
certificate "Issuer" replace " = " "=" replace ";" ", " == "C=US, ST=Denial, L=Springfield, O=Dis, CN=localhost"
certificate "Start-Date" isDate
certificate "Start-Date" dateFormat "%Y-%m-%d %H:%M:%S UTC" == "2026-12-11 13:59:52 UTC"
certificate "Expire-Date" isDate
certificate "Expire-Date" dateFormat "%Y-%m-%d %H:%M:%S UTC" == "2029-09-30 13:59:52 UTC"
certificate "Serial-Number" == "3a:92:c4:68:3c:31:92:08:3e:a8:dd:ed:aa:d1:1e:9e:48:87:f9:ea"

`Hello World!`
