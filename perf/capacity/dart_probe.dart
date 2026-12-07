// Alternate entry point for the original Flutter app. Copy into its lib/
// directory as capacity_probe.dart and build with flutter build macos -t.
import 'dart:async';
import 'dart:convert';
import 'dart:io';
import 'dart:math' as math;

import 'package:flutter/material.dart';
import 'package:provider/provider.dart';
import 'package:shared_preferences/shared_preferences.dart';

import 'app.dart';
import 'application/bootstrap/app_bootstrap.dart';
import 'core/broker/models/broker_entry_model.dart';
import 'core/broker/models/subscription_entry_model.dart';
import 'core/broker/models/subscription_history_policy_model.dart';
import 'core/mqtt/connection_status.dart';
import 'core/mqtt/models/mqtt_protocol_version_model.dart';
import 'core/ui/models/search_defaults.dart';
import 'features/monitor/controllers/monitor_workspace_controller.dart';
import 'features/monitor/widgets/topic_tree.dart';

Future<void> main(List<String> arguments) async {
  if (arguments.length != 2) {
    throw ArgumentError('Expected the loopback broker port and topic query.');
  }
  final port = int.parse(arguments.first);
  final query = arguments.last;
  final expand = Platform.environment['MQTT_MONITOR_CAPACITY_EXPANDED'] == '1';
  final scroll = Platform.environment['MQTT_MONITOR_CAPACITY_SCROLL'] == '1';
  final seed =
      int.tryParse(Platform.environment['MQTT_MONITOR_CAPACITY_SEED'] ?? '') ??
      0;
  WidgetsFlutterBinding.ensureInitialized();
  SharedPreferences.setMockInitialValues({});
  final app = await ProductionAppBootstrap().initialize();
  await app.uiPreferences.setDefaultSearchScope(SearchScope.topic);
  await app.uiPreferences.setThemeMode(ThemeMode.dark);
  final added = await app.brokerRepository.add(
    BrokerEntryModel(
      id: 'capacity-probe',
      name: 'Local performance broker',
      host: '127.0.0.1',
      port: port,
      protocolVersion: MqttProtocolVersionModel.v5,
      subscriptions: [
        SubscriptionEntryModel(
          id: 'capacity-data',
          topic: 'capacity/#',
          qos: 1,
          history: const SubscriptionHistoryPolicyModel(
            enabled: true,
            retention: 5,
          ),
        ),
      ],
    ),
  );
  if (!added) throw StateError('Could not configure the benchmark broker.');
  runApp(App(lifetime: app));
  app.mqttSession.reconnect();

  final heartbeat = Stopwatch()..start();
  var lastBeat = heartbeat.elapsedMicroseconds;
  var lastReport = lastBeat;
  var filterSet = query.isEmpty;
  var expanded = !expand;
  var jumps = 0;
  Element? tree;
  final lagUs = <int>[];
  Timer.periodic(const Duration(milliseconds: 50), (_) {
    final now = heartbeat.elapsedMicroseconds;
    lagUs.add(math.max(0, now - lastBeat - 50000));
    lastBeat = now;
    if (now - lastReport < 250000) return;
    lastReport = now;
    if (tree?.mounted != true) {
      tree = _findElement<TopicTree>(WidgetsBinding.instance.rootElement);
    }
    final controller = tree?.read<MonitorWorkspaceController>();
    if (!filterSet && controller != null) {
      controller.setFilter(query);
      filterSet = true;
    }
    var received = 0;
    var topics = 0;
    for (final root in app.topicProjection.roots) {
      final metrics = root.metricsNotifier.value;
      received += metrics.messageCount;
      topics += metrics.topicCount;
    }
    if (!expanded && topics >= seed && controller != null) {
      controller.expandAll();
      expanded = true;
    }
    if (scroll && received > seed) {
      final element = _findElement<Scrollable>(tree);
      if (element is StatefulElement && element.state is ScrollableState) {
        final position = (element.state as ScrollableState).position;
        if (position.hasContentDimensions && position.maxScrollExtent > 0) {
          jumps++;
          position.jumpTo(position.maxScrollExtent * (jumps % 5) / 4);
        }
      }
    }
    stdout.writeln(
      jsonEncode({
        'probe': true,
        'connected':
            filterSet &&
            app.mqttSession.connectionStatus == ConnectionStatus.connected,
        'received': received,
        'topics': topics,
        'visibleRows': controller?.visibleRows.length ?? 0,
        'scrollJumps': jumps,
        'lagUs': lagUs,
      }),
    );
    lagUs.clear();
  });
}

Element? _findElement<T extends Widget>(Element? root) {
  if (root == null || root.widget is T) return root;
  Element? result;
  root.visitChildren((child) {
    result ??= _findElement<T>(child);
  });
  return result;
}
