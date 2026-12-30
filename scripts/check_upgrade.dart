import 'dart:convert';
import 'dart:io';
import 'package:desktop_updater/src/core/release_descriptor.dart';
import 'package:desktop_updater/src/core/release_index.dart';
import 'package:desktop_updater/src/version_info.dart';
import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'github_release_source.dart';

Future<void> main(List<String> args) async {
  final assets = args.first;
  final version = args.last;
  final beta = version.contains('-');
  final base =
      'https://github.com/mijelsma/MQTT-Monitor/releases/download/v$version/';
  final feed = [
    {
      'tag_name': 'v$version',
      'prerelease': beta,
      'assets': [
        for (final file in Directory(assets).listSync())
          {
            'name': file.uri.pathSegments.last,
            'state': 'uploaded',
            'browser_download_url': '$base${file.uri.pathSegments.last}',
          },
      ],
    },
  ];
  final source = GitHubReleaseSource(
    releasesUrl: Uri.parse(
      'https://api.github.com/repos/mijelsma/MQTT-Monitor/releases',
    ),
    client: MockClient((_) async => http.Response(jsonEncode(feed), 200)),
  );
  if (beta && await source.findLatest(includePrereleases: false) != null) {
    throw StateError('Stable users must not see the beta');
  }
  final choice = await source.findLatest(includePrereleases: beta);
  if (choice == null ||
      choice.archiveUrl.toString() != '${base}app-archive.json') {
    throw StateError('Flutter could not discover v$version');
  }
  Map<String, dynamic> read(Uri url) =>
      jsonDecode(File('$assets/${url.pathSegments.last}').readAsStringSync());
  final index = ReleaseIndex.fromJson(read(choice.archiveUrl));
  for (final platform in ['macos', 'windows']) {
    final item = selectReleaseIndexItem(
      index: index,
      platform: platform,
      currentVersion: DesktopVersionInfo.parse('1.1.1+216'),
      channel: choice.channel,
    );
    if (item == null ||
        item.release.toString() != '${base}release-$platform.json') {
      throw StateError('Missing $platform descriptor');
    }
    final release = ReleaseDescriptor.fromJson(read(item.release));
    if (release.version != version ||
        item.version != version ||
        item.buildNumber != release.buildNumber ||
        release.platform != platform ||
        release.install.strategy !=
            (platform == 'macos' ? 'wholeBundleReplace' : 'innoInstaller') ||
        release.artifact.url.resolve('.').toString() != base ||
        File(
              '$assets/${release.artifact.url.pathSegments.last}',
            ).lengthSync() !=
            release.artifact.length) {
      throw StateError('Invalid update for $platform');
    }
    print('v1.1.1+216 selected v$version for $platform');
  }
}
