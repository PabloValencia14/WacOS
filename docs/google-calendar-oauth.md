# Google Calendar OAuth provisioning

WacOS Calendar supports two ways to provide a Google OAuth Desktop client:

1. A user can provision `oauth-client.json` at
   `%LOCALAPPDATA%\WacOS\GoogleCalendar\oauth-client.json`.
2. A distributor can provision the same filename at
   `%ProgramData%\WacOS\GoogleCalendar\oauth-client.json` during installation.

WacOS prefers the per-user file when both exist. When either provisioned file
exists, **Connect Google account** starts browser sign-in directly and does not
ask the user to create a Google Cloud project. If neither exists, the Calendar
app retains the existing JSON picker flow.

The file uses Google's installed-app JSON shape, with an `installed` object
containing `client_id` and `client_secret`. The package maintainer must create,
operate, and keep the OAuth consent configuration and Google Calendar API
available for the distributed client. Google may require consent-screen setup,
verification, test-user enrollment, or other policy steps depending on the
application's audience and requested distribution. Provisioning the file alone
does not bypass Google's consent or account policies.

Keep the file out of source control, release archives, diagnostics, and logs.
Install it outside the application directory with read access limited to the
intended local users and write access limited to administrators/the installer.
The OAuth client identifier and desktop-client secret are not treated by Google
as a strong confidential boundary for a native application; never put user
refresh/access tokens in this shared file. WacOS stores each user's resulting
refresh token and calendar cache separately under `%LOCALAPPDATA%` protected
with Windows DPAPI. Calendar access remains read-only (`calendar.readonly`),
and each user must complete Google's browser consent.

The provisioned configuration is read from the per-user `LOCALAPPDATA` path
first, then the machine-wide `ProgramData` path. WacOS does not fetch client
credentials from a service or embed them in the executable. If both files are
absent, use the existing JSON picker flow or provision one of these paths.

For a command-line sign-in or sync without opening the Calendar window, run
`WacOSCalendar.exe --connect-google-calendar`. It starts browser consent when
no account is connected; otherwise it refreshes the existing account. Exit code
0 means the sync completed and the saved snapshot was readable. Failures return
a nonzero exit code and print only sanitized error text. This command uses the
provisioned client file and the same per-user DPAPI-protected account storage.
